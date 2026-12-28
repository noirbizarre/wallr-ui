//! The Apply and Cancel actions, in a bar below every view: selecting a
//! wallpaper in any of them changes the monitors.

use adw::prelude::*;
use adw::{glib, gtk};

use super::previewer::transmit;
use super::store::Store;
use crate::state::{AppState, Cancellation, Connection};
use crate::wallr;

/// Shown while the draft differs from what was last applied.
pub(super) fn bar(store: &Store) -> gtk::ActionBar {
    let status = gtk::Label::builder()
        .wrap(true)
        .xalign(0.0)
        .label("Unapplied changes")
        .build();
    let cancel = gtk::Button::with_label("Cancel");
    cancel.connect_clicked(glib::clone!(
        #[strong]
        store,
        move |_| self::cancel(&store)
    ));
    let apply = gtk::Button::builder()
        .label("Apply")
        .css_classes(["suggested-action"])
        .build();
    apply.connect_clicked(glib::clone!(
        #[strong]
        store,
        move |_| self::apply(&store)
    ));

    let bar = gtk::ActionBar::new();
    bar.pack_start(&status);
    // Packed from the end, so Apply is the last button.
    bar.pack_end(&apply);
    bar.pack_end(&cancel);

    store.subscribe(glib::clone!(
        #[weak]
        bar,
        #[weak]
        status,
        #[weak]
        cancel,
        #[weak]
        apply,
        move |state| {
            bar.set_revealed(state.workflow.has_unapplied_changes());
            apply.set_sensitive(state.can_apply());
            cancel.set_sensitive(state.can_cancel());
            let unknown = state.connection == Connection::Reachable
                && state.cancellation() == Cancellation::Unknown;
            status.set_label(if unknown {
                "Unapplied changes. Cancel is not possible: the previous wallpapers are not known."
            } else {
                "Unapplied changes"
            });
        }
    ));
    bar
}

pub(super) fn apply(store: &Store) {
    let read_previous = store.read(AppState::reads_previous);
    let mut sent = None;
    store.update(|state| sent = state.begin_apply());
    let Some(settings) = sent else {
        return;
    };
    let store = store.clone();
    glib::spawn_future_local(async move {
        let request = settings.clone();
        transmit(
            &store,
            move || wallr::apply(&request, read_previous),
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
        transmit(
            &store,
            move || wallr::restore(&restore),
            |state| state.cancel_succeeded(&cancelled),
        )
        .await;
    });
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::state::Action;
    use crate::testing::{Desktop, button, label, until};

    /// The bar over a state that has one unapplied choice.
    fn chosen() -> (Store, gtk::ActionBar) {
        let store = Store::default();
        let bar = bar(&store);
        store.update(|state| {
            state.connection = Connection::Reachable;
            state
                .workflow
                .edit(|draft| draft.wallpaper = Some("/walls/a.png".into()));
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
            state
                .workflow
                .edit(|draft| draft.wallpaper = Some("/walls/a.png".into()));
        });

        assert!(bar.is_revealed());
        // Without a daemon there is nothing to apply to.
        assert!(!button(&bar, "Apply").is_sensitive());
    }

    #[test]
    fn apply_sends_the_draft_with_its_theme_and_hides_the_bar() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let (_store, bar) = chosen();

        button(&bar, "Apply").emit_clicked();

        until("the change is applied", || !bar.is_revealed());
        let previews = daemon.previews();
        assert_eq!(previews.len(), 1);
        assert!(previews[0].contains(r#""no_theme":false"#));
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

    #[test]
    fn cancel_before_anything_was_sent_only_resets_the_choice() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let (store, bar) = chosen();

        button(&bar, "Cancel").emit_clicked();

        assert_eq!(
            store.read(|state| state.workflow.draft().wallpaper.clone()),
            None
        );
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
            state.preview.mark_changed();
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

        store.update(|state| state.preview.mark_changed());

        assert!(!button(&bar, "Cancel").is_sensitive());
        let text =
            "Unapplied changes. Cancel is not possible: the previous wallpapers are not known.";
        assert!(label(&bar, text).is_some());
    }
}
