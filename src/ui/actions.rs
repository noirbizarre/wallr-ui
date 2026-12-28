//! The Save, Apply and Cancel actions, in a bar below every view: selecting a
//! wallpaper in any of them changes the monitors.

use adw::prelude::*;
use adw::{gio, glib, gtk};

use super::previewer::transmit;
use super::problem;
use super::store::Store;
use crate::i18n::{noop, tr};
use crate::state::{AppState, Cancellation, Connection, Problem, Transition};
use crate::{config, wallr};

const UNSAVABLE: &str =
    noop("Save writes one scaling mode and frame rate limit for all monitors, not one for each.");
const UNSAVABLE_TRANSITION: &str =
    noop("Save does not write the transition: wallr's configuration has no setting for it.");

/// Shown while the draft differs from what was last applied or saved.
pub(super) fn bar(store: &Store) -> gtk::ActionBar {
    let status = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .label(tr("Unapplied changes"))
        .build();
    let cancel = gtk::Button::with_label(tr("Cancel"));
    cancel.connect_clicked(glib::clone!(
        #[strong]
        store,
        move |_| self::cancel(&store)
    ));
    let apply = gtk::Button::builder()
        .label(tr("Apply"))
        .css_classes(["suggested-action"])
        .build();
    apply.connect_clicked(glib::clone!(
        #[strong]
        store,
        move |_| self::apply(&store)
    ));

    let save = gtk::Button::with_label(tr("Save"));
    save.set_tooltip_text(Some(tr("Write to wallr's configuration file")));
    save.connect_clicked(glib::clone!(
        #[strong]
        store,
        move |_| self::save(&store)
    ));

    let bar = gtk::ActionBar::new();
    bar.pack_start(&status);
    // Packed from the end, so Apply is the last button.
    bar.pack_end(&apply);
    bar.pack_end(&cancel);
    bar.pack_end(&save);

    store.subscribe(glib::clone!(
        #[weak]
        bar,
        #[weak]
        status,
        #[weak]
        cancel,
        #[weak]
        apply,
        #[weak]
        save,
        move |state| {
            let unapplied = state.workflow.has_unapplied_changes();
            bar.set_revealed(unapplied || state.has_unsaved_changes());
            save.set_sensitive(state.can_save());
            apply.set_sensitive(state.can_apply());
            cancel.set_sensitive(state.can_cancel());
            let unknown = state.connection == Connection::Reachable
                && state.cancellation() == Cancellation::Unknown;
            let mut limits = Vec::new();
            if state.has_unsaved_wallpaper() {
                let draft = state.workflow.draft();
                if draft.has_unsavable_difference() {
                    limits.push(tr(UNSAVABLE));
                }
                if draft.transition != Transition::default() {
                    limits.push(tr(UNSAVABLE_TRANSITION));
                }
            }
            save.set_tooltip_text(Some(&if limits.is_empty() {
                tr("Write to wallr's configuration file").into()
            } else {
                limits.join("\n")
            }));
            let text = if !unapplied && !state.has_unsaved_wallpaper() {
                tr("Unsaved image effects")
            } else if !unapplied {
                tr("Applied, not saved")
            } else if unknown {
                tr("Unapplied changes. Cancel is not possible: the previous wallpapers are not known.")
            } else if state.workflow.draft().has_wallpaper() && !state.has_unsaved_wallpaper() {
                tr("Saved, not applied")
            } else {
                tr("Unapplied changes")
            };
            // Said next to Save, before the user relies on it.
            limits.insert(0, text);
            status.set_label(&limits.join("\n"));
        }
    ));
    bar
}

/// Write the draft to wallr's configuration file.
pub(super) fn save(store: &Store) {
    let mut written = None;
    store.update(|state| written = state.begin_save());
    let Some(saving) = written else {
        return;
    };
    // Keeps the application running until the file is written, even if the
    // window is closed right after the click.
    let hold = gio::Application::default().map(|app| app.hold());
    let store = store.clone();
    glib::spawn_future_local(async move {
        let request = saving.clone();
        let saved = gio::spawn_blocking(move || {
            config::save(
                request.settings.as_ref(),
                &request.connected,
                &request.effects,
                &|name| std::env::var_os(name),
            )
        })
        .await;
        // wallr reads image effects only when it reloads.
        let reloads = matches!(saved, Ok(Ok(()))) && !saving.effects.is_empty();
        store.update(|state| match saved {
            Ok(Ok(())) => state.save_succeeded(saving),
            Ok(Err(error)) => state.save_failed(problem(&error)),
            Err(_) => state.save_failed(Problem {
                reason: tr("Saving crashed").into(),
                help: tr("Retry, and report the problem if it happens again.").into(),
            }),
        });
        if reloads {
            reload(&store).await;
        }
        drop(hold);
    });
}

/// Make wallr display the saved image effects.
pub(super) async fn reload(store: &Store) {
    store.update(|state| state.save.reload_problem = None);
    let reloaded = gio::spawn_blocking(wallr::reload).await;
    store.update(|state| {
        state.save.reload_problem = match reloaded {
            Ok(Ok(())) => None,
            Ok(Err(error)) => Some(problem(&error)),
            Err(_) => Some(Problem {
                reason: tr("Reloading wallr crashed").into(),
                help: tr("Retry, and report the problem if it happens again.").into(),
            }),
        };
    });
}

pub(super) fn apply(store: &Store) {
    let read_previous = store.read(AppState::reads_previous);
    let mut sent = None;
    store.update(|state| sent = state.begin_apply());
    let Some((settings, requests)) = sent else {
        return;
    };
    let store = store.clone();
    glib::spawn_future_local(async move {
        transmit(
            &store,
            move || wallr::send(&requests, read_previous),
            |state| state.apply_succeeded(settings),
        )
        .await;
    });
}

pub(super) fn cancel(store: &Store) {
    let cancelled = store.read(|state| state.workflow.draft().clone());
    let mut restore = None;
    store.update(|state| restore = state.begin_cancel());
    let Some(restore) = restore else {
        return;
    };
    let store = store.clone();
    glib::spawn_future_local(async move {
        let requests = restore.clone();
        transmit(
            &store,
            move || wallr::send(&requests, false),
            |state| state.cancel_succeeded(&cancelled, &restore),
        )
        .await;
    });
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::state::{Action, ImageEffect, Request, Values};
    use crate::testing::{Desktop, button, label, until};

    /// The bar over a state that has one unapplied choice.
    fn chosen() -> (Store, gtk::ActionBar) {
        let store = Store::default();
        let bar = bar(&store);
        store.update(|state| {
            state.connection = Connection::Reachable;
            state.edit(|choice| choice.wallpaper = Some("/walls/a.png".into()));
        });
        (store, bar)
    }

    fn failed(store: &Store) -> Option<Action> {
        store.read(|state| state.preview.problem().map(|(action, _)| action))
    }

    #[test]
    fn the_bar_is_shown_only_with_unapplied_changes() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let bar = bar(&store);
        assert!(!bar.is_revealed());

        store.update(|state| {
            state.edit(|choice| choice.wallpaper = Some("/walls/a.png".into()));
        });

        assert!(bar.is_revealed());
        // Without a daemon there is nothing to apply to.
        assert!(!button(&bar, "Apply").is_sensitive());
    }

    #[test]
    fn apply_sends_the_draft_with_its_theme_and_leaves_it_to_save() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let (_store, bar) = chosen();

        button(&bar, "Apply").emit_clicked();

        until("the change is applied", || {
            label(&bar, "Applied, not saved").is_some()
        });
        assert!(bar.is_revealed());
        assert!(!button(&bar, "Apply").is_sensitive());
        // Apply alone writes nothing.
        assert!(!config(&desktop).exists());
        let previews = daemon.previews();
        assert_eq!(previews.len(), 1);
        assert!(previews[0].contains(r#""no_theme":false"#));
    }

    /// Where the desktop of a test keeps wallr's configuration.
    fn config(desktop: &Desktop) -> std::path::PathBuf {
        desktop.home().join("config/wallr/config.yaml")
    }

    fn saved(store: &Store) -> u32 {
        store.read(|state| state.save.count)
    }

    #[test]
    fn save_writes_the_choice_without_sending_it_to_the_monitors() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let (store, bar) = chosen();

        button(&bar, "Save").emit_clicked();

        until("the choice is saved", || saved(&store) == 1);
        let file = std::fs::read_to_string(config(&desktop)).unwrap();
        assert!(file.contains("default: /walls/a.png"), "{file}");
        assert!(daemon.previews().is_empty());
        assert!(label(&bar, "Saved, not applied").is_some());
        assert!(!button(&bar, "Save").is_sensitive());
    }

    #[test]
    fn the_bar_is_hidden_once_the_choice_is_applied_and_saved() {
        let desktop = Desktop::start();
        let _daemon = desktop.wallr();
        let (_store, bar) = chosen();
        button(&bar, "Apply").emit_clicked();
        until("the change is applied", || {
            label(&bar, "Applied, not saved").is_some()
        });

        button(&bar, "Save").emit_clicked();

        until("the bar is hidden", || !bar.is_revealed());
    }

    #[test]
    fn a_failed_save_is_recorded_and_can_be_tried_again() {
        let desktop = Desktop::start();
        desktop.file("config/wallr/config.yaml", "daemon: [unclosed\n");
        let (store, bar) = chosen();

        button(&bar, "Save").emit_clicked();

        until("the failure is recorded", || {
            store.read(|state| state.save.problem.is_some())
        });
        assert_eq!(saved(&store), 0);
        assert!(bar.is_revealed());
        assert!(button(&bar, "Save").is_sensitive());
    }

    #[test]
    fn a_refused_apply_is_reported_and_stays_pending() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        daemon.behave(|wallr| wallr.refusal = Some("file not found"));
        let (store, bar) = chosen();

        button(&bar, "Apply").emit_clicked();

        until("the failure is recorded", || {
            failed(&store) == Some(Action::Apply)
        });
        assert!(bar.is_revealed());
    }

    #[test]
    fn an_apply_without_a_daemon_says_it_did_not_happen() {
        let _desktop = Desktop::start();
        let (store, bar) = chosen();

        button(&bar, "Apply").emit_clicked();

        until("the daemon is found missing", || {
            store.read(|state| matches!(state.connection, Connection::Unavailable { .. }))
        });
        assert_eq!(failed(&store), Some(Action::Apply));
    }

    /// Record that a preview reached the monitors.
    fn touch(state: &mut AppState) {
        let request = Request::new(None, state.choice());
        state.preview.begin(Action::Preview, vec![request.clone()]);
        state.answered(&request, true, None);
        state.finish();
    }

    #[test]
    fn cancel_before_anything_was_sent_only_resets_the_choice() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let (store, bar) = chosen();

        button(&bar, "Cancel").emit_clicked();

        assert_eq!(store.read(|state| state.choice().wallpaper.clone()), None);
        assert!(!bar.is_revealed());
        assert!(daemon.previews().is_empty());
    }

    #[test]
    fn cancel_after_a_preview_restores_what_the_monitors_displayed() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let (store, bar) = chosen();
        store.update(|state| {
            state
                .preview
                .remember_previous(vec![("DP-1".into(), "/walls/before.jpg".into())]);
            touch(state);
        });

        button(&bar, "Cancel").emit_clicked();

        until("the choice is cancelled", || !bar.is_revealed());
        let previews = daemon.previews();
        assert_eq!(previews.len(), 1);
        assert!(previews[0].contains("/walls/before.jpg"));
    }

    #[test]
    fn the_bar_says_when_cancel_is_not_possible() {
        let _desktop = Desktop::start();
        let (store, bar) = chosen();

        store.update(touch);

        assert!(!button(&bar, "Cancel").is_sensitive());
        let text =
            "Unapplied changes. Cancel is not possible: the previous wallpapers are not known.";
        assert!(label(&bar, text).is_some());
    }

    #[test]
    fn saving_image_effects_reloads_wallr() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let store = Store::default();
        let bar = bar(&store);
        store.update(|state| {
            state.effects.load(Values::default());
            state.effects.set(ImageEffect::Blur, 4.0);
        });
        assert!(label(&bar, "Unsaved image effects").is_some());

        button(&bar, "Save").emit_clicked();

        until("wallr is told to reload", || daemon.reloads() == 1);
        let file = std::fs::read_to_string(config(&desktop)).unwrap();
        assert!(file.contains("blur: 4"), "{file}");
        assert!(store.read(|state| state.save.reload_problem.is_none()));
    }

    #[test]
    fn effects_saved_without_a_daemon_are_reported_as_not_displayed() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let bar = bar(&store);
        store.update(|state| {
            state.effects.load(Values::default());
            state.effects.set(ImageEffect::Blur, 4.0);
        });

        button(&bar, "Save").emit_clicked();

        until("the failure is recorded", || {
            store.read(|state| state.save.reload_problem.is_some())
        });
        assert_eq!(saved(&store), 1);
    }
}
