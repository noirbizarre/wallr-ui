//! Sends the draft to the monitors as the user edits it, whichever view is
//! open.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use adw::{gio, glib};

use super::problem;
use super::store::{Store, WeakStore};
use crate::error::Error;
use crate::state::{Problem, Settings};
use crate::wallr;

/// Long enough to skip the wallpapers passed over with the arrow keys, short
/// enough to feel live.
const DEBOUNCE: Duration = Duration::from_millis(300);

/// The preview waiting for the user to stop editing.
type Pending = Rc<RefCell<Option<(Settings, glib::SourceId)>>>;

pub(super) fn follow(store: &Store) {
    let pending = Pending::default();
    let weak = store.downgrade();
    store.subscribe(move |state| {
        let next = state.next_preview();
        // Other changes, such as a poll of the daemon, must not restart the
        // wait.
        if pending.borrow().as_ref().map(|(settings, _)| settings) == next.as_ref() {
            return;
        }
        if let Some((_, timer)) = pending.take() {
            timer.remove();
        }
        if let Some(settings) = next {
            pending.replace(Some((settings, wait(&weak, &pending))));
        }
    });
}

fn wait(store: &WeakStore, pending: &Pending) -> glib::SourceId {
    let store = store.clone();
    let pending = Rc::clone(pending);
    glib::timeout_add_local_once(DEBOUNCE, move || {
        // Taken first: removing a timer that has fired panics.
        let Some((settings, _)) = pending.take() else {
            return;
        };
        if let Some(store) = store.upgrade() {
            glib::spawn_future_local(send(store, settings));
        }
    })
}

async fn send(store: Store, settings: Settings) {
    let read_previous = store.read(|state| state.preview.previous().is_none());
    store.update(|state| state.preview.begin(settings.clone()));
    // On a worker thread: wallr answers once the wallpaper is decoded.
    let previewed = gio::spawn_blocking(move || wallr::preview(&settings, read_previous)).await;
    store.update(|state| {
        let Ok(previewed) = previewed else {
            // The worker panicked; the panic hook has already reported it.
            return state.preview.failed(Problem {
                reason: "Sending the preview crashed".into(),
                help: "Retry, and report the problem if it happens again.".into(),
            });
        };
        if let Some(displayed) = previewed.previous {
            state.preview.remember_previous(displayed);
        }
        match previewed.result {
            Ok(()) => state.preview.succeeded(),
            // Sent again once a poll finds the daemon.
            Err(error @ Error::DaemonUnavailable { .. }) => {
                state.preview.not_sent();
                let Problem { reason, help } = problem(&error);
                state.daemon_lost(reason, help);
            }
            Err(error) => state.preview.failed(problem(&error)),
        }
    });
}
