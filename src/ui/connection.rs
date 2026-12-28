//! Follows the daemon by polling it, since wallr sends no events.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use adw::{gio, glib};

use super::problem;
use super::store::Store;
use crate::i18n::tr;
use crate::state::{AppState, Connection, Problem};
use crate::{error, wallr};

/// Often enough to notice a restart, rare enough to cost nothing.
const INTERVAL_SECONDS: u32 = 3;

#[derive(Clone)]
pub(super) struct Poller {
    store: Store,
    /// At most one poll at a time, so that a slow answer can never overwrite a
    /// newer one.
    busy: Rc<Cell<bool>>,
}

impl Poller {
    pub(super) fn new(store: Store) -> Self {
        Self {
            store,
            busy: Rc::default(),
        }
    }

    /// Poll until `window` is gone.
    pub(super) fn follow(&self, window: &adw::ApplicationWindow) {
        let poller = self.clone();
        let window = window.downgrade();
        glib::spawn_future_local(async move {
            while window.upgrade().is_some() {
                poller.poll().await;
                glib::timeout_future_seconds(INTERVAL_SECONDS).await;
            }
        });
    }

    /// Poll now, at the user's request.
    pub(super) fn retry(&self) {
        if self.busy.get() {
            return;
        }
        // Only here: showing it on every poll would make the banner flicker.
        self.store
            .update(|state| state.connection = Connection::Checking);
        let poller = self.clone();
        glib::spawn_future_local(async move { poller.poll().await });
    }

    async fn poll(&self) {
        if self.busy.replace(true) {
            return;
        }
        // On a worker thread, so a stuck socket never freezes the window.
        let result = gio::spawn_blocking(wallr::poll).await;
        self.store.update(|state| match result {
            Ok(poll) => {
                state.socket = poll.socket;
                match poll.report {
                    Ok(report) => state.daemon_answered(report),
                    Err(error) => failed(state, &error),
                }
            }
            // The worker panicked; the panic hook has already reported it.
            Err(_) => state.daemon_lost(
                tr("The connection check crashed").into(),
                tr("Retry, and report the problem if it happens again.").into(),
            ),
        });
        self.busy.set(false);
    }
}

/// Record why the daemon cannot be used.
fn failed(state: &mut AppState, error: &error::Error) {
    let Problem { reason, help } = problem(error);
    match error {
        error::Error::UnsupportedVersion { version, .. } => {
            state.daemon_lost(reason.clone(), help.clone());
            // It does answer, so say which version needs the upgrade.
            state.daemon.version = Some(*version);
            state.connection = Connection::Incompatible { reason, help };
        }
        _ => state.daemon_lost(reason, help),
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::state::Version;
    use crate::testing::{Desktop, until};

    fn connection(store: &Store) -> Connection {
        store.read(|state| state.connection.clone())
    }

    #[test]
    fn a_daemon_that_is_lost_and_back_is_noticed_on_retry() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let store = Store::default();
        let poller = Poller::new(store.clone());

        poller.retry();
        until("the daemon answers", || {
            connection(&store) == Connection::Reachable
        });
        assert_eq!(store.read(|state| state.monitors.len()), 1);

        daemon.behave(|wallr| wallr.offline = true);
        poller.retry();
        until("the daemon is lost", || {
            matches!(connection(&store), Connection::Unavailable { .. })
        });

        daemon.behave(|wallr| wallr.offline = false);
        poller.retry();
        until("the daemon is back", || {
            connection(&store) == Connection::Reachable
        });
    }

    #[test]
    fn an_old_daemon_is_reported_with_its_version() {
        let desktop = Desktop::start();
        desktop.wallr().behave(|wallr| wallr.version = "0.8.0");
        let store = Store::default();

        Poller::new(store.clone()).retry();

        until("the version is refused", || {
            matches!(connection(&store), Connection::Incompatible { .. })
        });
        assert_eq!(
            store.read(|state| state.daemon.version),
            Some(Version {
                major: 0,
                minor: 8,
                patch: 0
            })
        );
    }

    #[test]
    fn a_retry_during_a_poll_does_nothing() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let poller = Poller::new(store.clone());
        store.update(|state| state.connection = Connection::Reachable);
        poller.busy.set(true);

        poller.retry();

        assert_eq!(connection(&store), Connection::Reachable);
    }
}
