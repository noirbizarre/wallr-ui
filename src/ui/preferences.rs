//! Loads and saves wallr-ui's preferences, and applies the color scheme.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use adw::{gio, glib};

use super::problem;
use super::store::Store;
use crate::error::Result;
use crate::i18n::tr;
use crate::preferences;
use crate::state::{ColorScheme, Preferences, Problem};

#[derive(Clone)]
pub(super) struct Keeper(Rc<Inner>);

struct Inner {
    store: Store,
    /// Where to save. `None` when the file could not be read, so that it is
    /// not replaced.
    path: RefCell<Option<PathBuf>>,
    saving: Cell<bool>,
    unsaved: Cell<bool>,
}

impl Keeper {
    pub(super) fn new(store: Store) -> Self {
        let shown = Cell::new(None);
        store.subscribe(move |state| {
            let scheme = state.preferences.color_scheme;
            // Only on a change: the store notifies for every change of state.
            if shown.replace(Some(scheme)) != Some(scheme) {
                adw::StyleManager::default().set_color_scheme(match scheme {
                    ColorScheme::System => adw::ColorScheme::Default,
                    ColorScheme::Light => adw::ColorScheme::ForceLight,
                    ColorScheme::Dark => adw::ColorScheme::ForceDark,
                });
            }
        });
        Self(Rc::new(Inner {
            store,
            path: RefCell::default(),
            saving: Cell::default(),
            unsaved: Cell::default(),
        }))
    }

    /// Read the preferences, then call `loaded`. What depends on them waits, so
    /// that nothing is previewed before the user's choice is known.
    pub(super) fn load(&self, loaded: impl FnOnce() + 'static) {
        let keeper = self.clone();
        glib::spawn_future_local(async move {
            let (path, preferences, error) = match gio::spawn_blocking(read).await {
                Ok(Ok((path, preferences))) => (Some(path), preferences, None),
                Ok(Err(error)) => (None, Preferences::default(), Some(problem(&error))),
                // The worker panicked; the panic hook has already reported it.
                Err(_) => (None, Preferences::default(), Some(crashed())),
            };
            keeper.0.path.replace(path);
            keeper.0.store.update(|state| {
                state.preferences = preferences;
                state.preferences_problem = error;
                state.preferences_loaded = true;
            });
            loaded();
        });
    }

    /// Change a preference and save it at once.
    pub(super) fn change(&self, change: impl FnOnce(&mut Preferences)) {
        let mut preferences = self.0.store.read(|state| state.preferences);
        change(&mut preferences);
        // Showing the loaded values in the controls is not a change.
        if preferences == self.0.store.read(|state| state.preferences) {
            return;
        }
        self.0.store.update(|state| state.preferences = preferences);
        self.save();
    }

    /// One write at a time, so that an older one can never land after a newer
    /// one.
    fn save(&self) {
        self.0.unsaved.set(true);
        if self.0.saving.replace(true) {
            return;
        }
        let keeper = self.clone();
        // Keeps the application running until the file is written.
        let hold = gio::Application::default().map(|app| {
            use adw::prelude::ApplicationExtManual;
            app.hold()
        });
        glib::spawn_future_local(async move {
            while keeper.0.unsaved.replace(false) {
                let Some(path) = keeper.0.path.borrow().clone() else {
                    break;
                };
                let preferences = keeper.0.store.read(|state| state.preferences);
                let saved =
                    gio::spawn_blocking(move || preferences::save(preferences, &path)).await;
                let error = match saved {
                    Ok(Ok(())) => None,
                    Ok(Err(error)) => Some(problem(&error)),
                    Err(_) => Some(crashed()),
                };
                keeper
                    .0
                    .store
                    .update(|state| state.preferences_problem = error);
            }
            keeper.0.saving.set(false);
            drop(hold);
        });
    }
}

fn read() -> Result<(PathBuf, Preferences)> {
    let path = preferences::path(&|name| std::env::var_os(name))?;
    let preferences = preferences::load(&path)?;
    Ok((path, preferences))
}

fn crashed() -> Problem {
    Problem {
        reason: tr("Handling the preferences crashed").into(),
        help: tr("Restart wallr-ui, and report the problem if it happens again.").into(),
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::testing::{Desktop, pass, until};

    const SAVED: &str = "config/wallr-ui/preferences.json";

    fn loaded() -> (Store, Keeper) {
        let store = Store::default();
        let keeper = Keeper::new(store.clone());
        keeper.load(|| {});
        until("the preferences are read", || {
            store.read(|state| state.preferences_loaded)
        });
        (store, keeper)
    }

    #[test]
    fn a_changed_preference_is_saved_and_applied() {
        let desktop = Desktop::start();
        let (_store, keeper) = loaded();

        keeper.change(|preferences| preferences.color_scheme = ColorScheme::Dark);

        assert_eq!(
            adw::StyleManager::default().color_scheme(),
            adw::ColorScheme::ForceDark
        );
        until("the file is written", || {
            std::fs::read_to_string(desktop.home().join(SAVED))
                .is_ok_and(|content| content.contains("dark"))
        });
    }

    #[test]
    fn a_damaged_file_is_reported_and_left_alone() {
        let desktop = Desktop::start();
        let saved = desktop.file(SAVED, "{");
        let (store, keeper) = loaded();

        keeper.change(|preferences| preferences.preview_on_select = false);
        pass(std::time::Duration::from_millis(100));

        assert!(store.read(|state| state.preferences_problem.is_some()));
        assert!(!store.read(|state| state.preferences.preview_on_select));
        assert_eq!(std::fs::read_to_string(saved).unwrap(), "{");
    }
}
