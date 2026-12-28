//! Where saving to wallr's configuration stands.

use super::library::Problem;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Save {
    pub(crate) running: bool,
    /// Grows with each success, so that the view can tell a new one.
    pub(crate) count: u32,
    /// Why the last save failed.
    pub(crate) problem: Option<Problem>,
    /// Why wallr did not reload the saved image effects.
    pub(crate) reload_problem: Option<Problem>,
}
