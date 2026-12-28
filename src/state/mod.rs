//! What the UI knows, independent of how it is drawn or transported.
//!
//! No GTK, file or socket access belongs here: that is what lets the
//! preview/apply/save/cancel rules be tested without a display or a daemon.
//! `tests/architecture.rs` enforces it.

mod settings;
mod workflow;

pub(crate) use workflow::Workflow;

/// Everything the views render.
///
/// It lives as long as the main window. Only the persisted settings outlive it,
/// through wallr's configuration file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AppState {
    pub(crate) connection: Connection,
    /// Names of the connected outputs, as wallr reports them.
    /// Filled by monitor discovery, issue #9.
    pub(crate) monitors: Vec<String>,
    /// Edited by the draft preview, issue #6.
    pub(crate) workflow: Workflow,
}

/// Whether the wallr daemon can be reached.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Connection {
    /// No answer yet. Distinct from unavailable so that no error flashes on
    /// screen while the first check is still running.
    #[default]
    Checking,
    Reachable,
    /// Text rather than the error itself, so the state stays cloneable and
    /// does not depend on the integration layer.
    Unavailable {
        reason: String,
        help: String,
    },
}
