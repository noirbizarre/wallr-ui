//! Sends the draft to the monitors as the user edits it, whichever view is
//! open.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use adw::{gio, glib};

use super::problem;
use super::store::{Store, WeakStore};
use crate::error::Error;
use crate::state::{AppState, Problem, Settings};
use crate::wallr::{self, Outcome};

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
    let read_previous = store.read(AppState::reads_previous);
    store.update(|state| state.preview.begin(settings.clone()));
    transmit(
        &store,
        move || wallr::preview(&settings, read_previous),
        |state| state.preview.succeeded(),
    )
    .await;
}

/// Run `request` and record what it led to. `succeeded` records its success.
pub(super) async fn transmit(
    store: &Store,
    request: impl FnOnce() -> Outcome + Send + 'static,
    succeeded: impl FnOnce(&mut AppState),
) {
    // On a worker thread: wallr answers once the wallpaper is decoded.
    let outcome = gio::spawn_blocking(request).await;
    store.update(|state| {
        let Ok(outcome) = outcome else {
            // The worker panicked; the panic hook has already reported it. How
            // far it got is not known.
            state.preview.mark_changed();
            return state.preview.failed(Problem {
                reason: "Sending to the monitors crashed".into(),
                help: "Retry, and report the problem if it happens again.".into(),
            });
        };
        if let Some(displayed) = outcome.previous {
            state.preview.remember_previous(displayed);
        }
        if outcome.changed {
            state.preview.mark_changed();
        }
        match outcome.result {
            Ok(()) => succeeded(state),
            Err(error @ Error::DaemonUnavailable { .. }) => {
                let lost = problem(&error);
                // A preview is sent again once a poll finds the daemon.
                state.preview.not_sent(lost.clone());
                state.daemon_lost(lost.reason, lost.help);
            }
            Err(error) => state.preview.failed(problem(&error)),
        }
    });
}
