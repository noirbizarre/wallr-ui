//! Carries out what the user asks of the library: scanning, changing folders
//! and marking favourites.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use adw::{gio, glib};

use super::problem;
use super::store::Store;
use crate::error::Result;
use crate::i18n::tr;
use crate::library::{self, Scan, Settings};
use crate::state::Problem;

#[derive(Clone)]
pub(super) struct Scanner(Rc<Inner>);

struct Inner {
    store: Store,
    /// `None` until loaded, so that nothing can overwrite the file before it
    /// was read.
    settings: RefCell<Option<Settings>>,
    /// Where to save. `None` when the file could not be read, so that it is
    /// not replaced and the user's folders lost.
    path: RefCell<Option<PathBuf>>,
    /// Counts scans, so that a slow one cannot overwrite a newer one.
    generation: Cell<u64>,
    saving: Cell<bool>,
    unsaved: Cell<bool>,
}

impl Scanner {
    pub(super) fn new(store: Store) -> Self {
        Self(Rc::new(Inner {
            store,
            settings: RefCell::default(),
            path: RefCell::default(),
            generation: Cell::default(),
            saving: Cell::default(),
            unsaved: Cell::default(),
        }))
    }

    /// Read the folders and favourites, then scan.
    pub(super) fn start(&self) {
        let scanner = self.clone();
        self.0.store.update(|state| state.library.scanning = true);
        glib::spawn_future_local(async move {
            let loaded = gio::spawn_blocking(load).await;
            let (path, settings, error) = match loaded {
                Ok(Ok((path, settings))) => (Some(path), settings, None),
                Ok(Err(error)) => (None, Settings::default(), Some(problem(&error))),
                // The worker panicked; the panic hook has already reported it.
                Err(_) => (None, Settings::default(), Some(crashed())),
            };
            scanner.0.path.replace(path);
            let favourites = Arc::new(settings.favourites.clone());
            scanner.0.settings.replace(Some(settings));
            scanner.0.store.update(|state| {
                state.library.favourites = favourites;
                state.library.settings_problem = error;
            });
            scanner.refresh();
        });
    }

    /// Look through the folders again.
    pub(super) fn refresh(&self) {
        let Some(chosen) = self
            .0
            .settings
            .borrow()
            .as_ref()
            .map(|settings| settings.folders.clone())
        else {
            return;
        };
        let generation = self.0.generation.get() + 1;
        self.0.generation.set(generation);
        self.0.store.update(|state| state.library.scanning = true);
        // GLib reads `user-dirs.dirs`, which the views must not do themselves.
        let pictures = glib::user_special_dir(glib::UserDirectory::Pictures);
        let home = glib::home_dir();
        let scanner = self.clone();
        glib::spawn_future_local(async move {
            let result = gio::spawn_blocking(move || {
                let folders = chosen.unwrap_or_else(|| {
                    library::default_folder(pictures.as_deref(), &home)
                        .into_iter()
                        .collect()
                });
                let scan = library::scan(&folders);
                (folders, scan)
            })
            .await;
            if scanner.0.generation.get() == generation {
                scanner.show(result.ok());
            }
        });
    }

    fn show(&self, result: Option<(Vec<PathBuf>, Scan)>) {
        self.0.store.update(|state| {
            let library = &mut state.library;
            library.scanning = false;
            library.scanned = true;
            let Some((folders, scan)) = result else {
                library.scan_problems = Arc::new(vec![crashed()]);
                return;
            };
            library.folders = folders;
            // An unchanged list is kept, so that the grid does not scroll back
            // to the top.
            if *library.wallpapers != scan.wallpapers {
                library.wallpapers = Arc::new(scan.wallpapers);
            }
            library.scan_problems = Arc::new(scan.problems.iter().map(problem).collect());
        });
    }

    pub(super) fn add_folder(&self, folder: PathBuf) {
        self.change_folders(|folders| {
            if !folders.contains(&folder) {
                folders.push(folder);
            }
        });
    }

    pub(super) fn remove_folder(&self, folder: &PathBuf) {
        self.change_folders(|folders| folders.retain(|other| other != folder));
    }

    fn change_folders(&self, change: impl FnOnce(&mut Vec<PathBuf>)) {
        // What is on screen, which is the default until the first change.
        let mut folders = self.0.store.read(|state| state.library.folders.clone());
        change(&mut folders);
        if let Some(settings) = self.0.settings.borrow_mut().as_mut() {
            settings.folders = Some(folders.clone());
        } else {
            return;
        }
        self.0.store.update(|state| state.library.folders = folders);
        self.save();
        self.refresh();
    }

    pub(super) fn set_favourite(&self, wallpaper: PathBuf, favourite: bool) {
        let favourites = {
            let mut settings = self.0.settings.borrow_mut();
            let Some(settings) = settings.as_mut() else {
                return;
            };
            if favourite {
                settings.favourites.insert(wallpaper);
            } else {
                settings.favourites.remove(&wallpaper);
            }
            Arc::new(settings.favourites.clone())
        };
        self.0
            .store
            .update(|state| state.library.favourites = favourites);
        self.save();
    }

    /// Write the settings, one write at a time so that an older one can never
    /// land after a newer one.
    fn save(&self) {
        self.0.unsaved.set(true);
        if self.0.saving.replace(true) {
            return;
        }
        let scanner = self.clone();
        // Keeps the application running until the file is written, even if the
        // window is closed right after a change.
        let hold = gio::Application::default().map(|app| {
            use adw::prelude::ApplicationExtManual;
            app.hold()
        });
        glib::spawn_future_local(async move {
            while scanner.0.unsaved.replace(false) {
                let path = scanner.0.path.borrow().clone();
                let settings = scanner.0.settings.borrow().clone();
                let (Some(path), Some(settings)) = (path, settings) else {
                    break;
                };
                let saved = gio::spawn_blocking(move || settings.save(&path)).await;
                let error = match saved {
                    Ok(Ok(())) => None,
                    Ok(Err(error)) => Some(problem(&error)),
                    Err(_) => Some(crashed()),
                };
                scanner
                    .0
                    .store
                    .update(|state| state.library.settings_problem = error);
            }
            scanner.0.saving.set(false);
            drop(hold);
        });
    }
}

fn load() -> Result<(PathBuf, Settings)> {
    let path = library::settings_path(&|name| std::env::var_os(name))?;
    let settings = Settings::load(&path)?;
    Ok((path, settings))
}

fn crashed() -> Problem {
    Problem {
        reason: tr("Reading the library crashed").into(),
        help: tr("Refresh, and report the problem if it happens again.").into(),
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::testing::{Desktop, until};

    const SAVED: &str = "config/wallr-ui/library.json";

    fn started() -> (Store, Scanner) {
        let store = Store::default();
        let scanner = Scanner::new(store.clone());
        scanner.start();
        until("the library is scanned", || {
            store.read(|state| state.library.scanned && !state.library.scanning)
        });
        (store, scanner)
    }

    fn settings_problem(store: &Store) -> Option<Problem> {
        store.read(|state| state.library.settings_problem.clone())
    }

    #[test]
    fn a_folder_added_twice_is_saved_once() {
        let desktop = Desktop::start();
        desktop.image("walls/lake.png");
        let walls = desktop.home().join("walls");
        let (store, scanner) = started();

        scanner.add_folder(walls.clone());
        scanner.add_folder(walls.clone());

        until("the folder is scanned and saved", || {
            store.read(|state| state.library.wallpapers.len() == 1)
                && std::fs::read_to_string(desktop.home().join(SAVED))
                    .is_ok_and(|content| content.matches("walls\"").count() == 1)
        });
    }

    #[test]
    fn a_damaged_settings_file_is_reported_and_left_alone() {
        let desktop = Desktop::start();
        let saved = desktop.file(SAVED, "{");

        let (store, scanner) = started();
        scanner.set_favourite("/walls/a.png".into(), true);
        crate::testing::pass(std::time::Duration::from_millis(100));

        assert!(settings_problem(&store).is_some());
        assert_eq!(std::fs::read_to_string(saved).unwrap(), "{");
    }

    #[test]
    fn a_failed_save_is_reported() {
        let desktop = Desktop::start();
        let (store, scanner) = started();
        // A file where the folder should be.
        desktop.file("config/wallr-ui", "");

        scanner.set_favourite("/walls/a.png".into(), true);

        until("the failure is reported", || {
            settings_problem(&store).is_some()
        });
    }

    #[test]
    fn nothing_changes_before_the_settings_are_read() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let scanner = Scanner::new(store.clone());

        scanner.add_folder("/walls".into());
        scanner.set_favourite("/walls/a.png".into(), true);
        scanner.refresh();

        assert!(store.read(|state| state.library.folders.is_empty()
            && state.library.favourites.is_empty()
            && !state.library.scanning));
    }
}
