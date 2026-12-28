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
