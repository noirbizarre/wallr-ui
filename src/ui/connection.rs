//! Follows the daemon by polling it, since wallr sends no events.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use adw::{gio, glib};
use miette::Diagnostic;

use super::store::Store;
use crate::state::{AppState, Connection};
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
            Ok(Ok(report)) => state.daemon_answered(report),
            Ok(Err(error)) => failed(state, &error),
            // The worker panicked; the panic hook has already reported it.
            Err(_) => state.daemon_lost(
                "The connection check crashed".into(),
                "Retry, and report the problem if it happens again.".into(),
            ),
        });
        self.busy.set(false);
    }
}

/// Flatten an error into what a view can show: what failed and what to do.
fn failed(state: &mut AppState, error: &error::Error) {
    let reason = match std::error::Error::source(error) {
        Some(source) => format!("{error}: {source}"),
        None => error.to_string(),
    };
    let help = error
        .help()
        .map(|help| help.to_string())
        .unwrap_or_default();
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
