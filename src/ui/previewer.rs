//! Sends the draft to the monitors as the user edits it, whichever view is
//! open.

use std::cell::RefCell;
use std::rc::Rc;
use std::time::Duration;

use adw::{gio, glib};

use super::problem;
use super::store::{Store, WeakStore};
use crate::error::Error;
use crate::i18n::tr;
use crate::state::{Action, AppState, Problem, Request};
use crate::wallr::{self, Outcome};

/// Long enough to skip the wallpapers passed over with the arrow keys, short
/// enough to feel live.
const DEBOUNCE: Duration = Duration::from_millis(300);

/// The preview waiting for the user to stop editing.
type Pending = Rc<RefCell<Option<(Vec<Request>, glib::SourceId)>>>;

pub(super) fn follow(store: &Store) {
    let pending = Pending::default();
    let weak = store.downgrade();
    store.subscribe(move |state| {
        let next = state.next_preview();
        // Other changes, such as a poll of the daemon, must not restart the
        // wait.
        if pending.borrow().as_ref().map(|(requests, _)| requests) == next.as_ref() {
            return;
        }
        if let Some((_, timer)) = pending.take() {
            timer.remove();
        }
        if let Some(requests) = next {
            pending.replace(Some((requests, wait(&weak, &pending))));
        }
    });
}

fn wait(store: &WeakStore, pending: &Pending) -> glib::SourceId {
    let store = store.clone();
    let pending = Rc::clone(pending);
    glib::timeout_add_local_once(DEBOUNCE, move || {
        // Taken first: removing a timer that has fired panics.
        let Some((requests, _)) = pending.take() else {
            return;
        };
        if let Some(store) = store.upgrade() {
            glib::spawn_future_local(send(store, requests));
        }
    })
}

async fn send(store: Store, requests: Vec<Request>) {
    let read_previous = store.read(AppState::reads_previous);
    store.update(|state| state.preview.begin(Action::Preview, requests.clone()));
    transmit(
        &store,
        move || wallr::send(&requests, read_previous),
        |_| {},
    )
    .await;
}

/// Run `request`, which sends the requests in flight, and record what it led to.
/// `succeeded` records the success of them all.
pub(super) async fn transmit(
    store: &Store,
    request: impl FnOnce() -> Outcome + Send + 'static,
    succeeded: impl FnOnce(&mut AppState),
) {
    // On a worker thread: wallr answers once the wallpaper is decoded.
    let outcome = gio::spawn_blocking(request).await;
    store.update(|state| {
        let Ok(outcome) = outcome else {
            // The panic hook has already reported it.
            return state.preview.crashed(Problem {
                reason: tr("Sending to the monitors crashed").into(),
                help: tr("Retry, and report the problem if it happens again.").into(),
            });
        };
        if let Some(displayed) = outcome.previous {
            state.preview.remember_previous(displayed);
        }
        let requests = state.preview.requests().to_vec();
        let answers: Vec<_> = match outcome.answers {
            Ok(answers) => answers
                .into_iter()
                .map(|answer| (answer.changed, answer.result.err()))
                .collect(),
            // Nothing was sent, so every request failed for the same reason.
            Err(error) => {
                let lost = matches!(error, Error::DaemonUnavailable { .. });
                let problem = problem(&error);
                for request in &requests {
                    if lost {
                        state.not_sent(request, problem.clone());
                    } else {
                        state.answered(request, false, Some(problem.clone()));
                    }
                }
                state.finish();
                if lost {
                    state.daemon_lost(problem.reason, problem.help);
                }
                return;
            }
        };
        let mut failed = false;
        let mut lost = None;
        for (request, (changed, error)) in requests.iter().zip(answers) {
            failed |= error.is_some();
            match error {
                Some(error @ Error::DaemonUnavailable { .. }) => {
                    let problem = problem(&error);
                    // A preview is sent again once a poll finds the daemon.
                    state.not_sent(request, problem.clone());
                    lost = Some(problem);
                }
                error => state.answered(request, changed, error.as_ref().map(problem)),
            }
        }
        state.finish();
        if !failed {
            succeeded(state);
        }
        if let Some(lost) = lost {
            state.daemon_lost(lost.reason, lost.help);
        }
    });
}

#[cfg(test)]
mod tests {
    use std::time::Instant;

    use pretty_assertions::assert_eq;

    use super::*;
    use crate::state::Connection;
    use crate::testing::{Desktop, pass, until};

    fn following() -> Store {
        let store = Store::default();
        follow(&store);
        store.update(|state| state.connection = Connection::Reachable);
        store
    }

    fn choose(store: &Store, wallpaper: &str) {
        store.update(|state| state.edit(|choice| choice.wallpaper = Some(wallpaper.into())));
    }

    #[test]
    fn only_the_last_of_quick_edits_is_previewed() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let store = following();

        choose(&store, "/walls/a.png");
        choose(&store, "/walls/b.png");
        choose(&store, "/walls/c.png");

        until("the preview is shown", || {
            store.read(AppState::previews_draft)
        });
        pass(DEBOUNCE * 2);
        let previews = daemon.previews();
        assert_eq!(previews.len(), 1);
        assert!(previews[0].contains("/walls/c.png"));
        assert!(previews[0].contains(r#""no_theme":true"#));
        assert!(store.read(|state| state.preview.previous().is_some()));
    }

    #[test]
    fn each_edit_restarts_the_wait() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let store = following();
        choose(&store, "/walls/a.png");
        pass(DEBOUNCE / 2);

        let edited = Instant::now();
        choose(&store, "/walls/b.png");
        until("the preview is sent", || !daemon.previews().is_empty());

        // GLib may fire a few milliseconds early.
        assert!(edited.elapsed() >= DEBOUNCE * 9 / 10);
        assert!(daemon.previews()[0].contains("/walls/b.png"));
    }

    #[test]
    fn a_refused_preview_is_not_repeated() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        daemon.behave(|wallr| wallr.refusal = Some("daemon is paused"));
        let store = following();

        choose(&store, "/walls/a.png");
        until("the failure is recorded", || {
            store.read(|state| state.preview.problem().is_some())
        });
        pass(DEBOUNCE * 2);

        assert_eq!(daemon.previews().len(), 1);
        assert_eq!(
            store.read(|state| state.preview.problem().map(|(action, _)| action)),
            Some(Action::Preview)
        );
    }

    #[test]
    fn a_preview_that_finds_no_daemon_waits_for_it() {
        let desktop = Desktop::start();
        let store = following();

        choose(&store, "/walls/a.png");
        until("the daemon is found missing", || {
            store.read(|state| matches!(state.connection, Connection::Unavailable { .. }))
        });
        let daemon = desktop.wallr();
        store.update(|state| state.connection = Connection::Reachable);

        until("the preview is sent", || daemon.previews().len() == 1);
    }

    #[test]
    fn a_crashed_request_is_reported() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let done = Rc::new(std::cell::Cell::new(false));
        let flag = Rc::clone(&done);
        let sender = store.clone();
        let choice = crate::state::Choice::default();
        store.update(|state| {
            state
                .preview
                .begin(Action::Preview, vec![Request::new(None, &choice)]);
        });

        glib::spawn_future_local(async move {
            transmit(&sender, || panic!("a bug"), |_| {}).await;
            flag.set(true);
        });
        until("the request is over", || done.get());

        assert!(store.read(|state| state.preview.problem().is_some()));
    }
}
