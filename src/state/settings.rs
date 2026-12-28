//! The wallpaper settings that move through the workflow.

use std::collections::BTreeSet;
use std::path::PathBuf;

/// One complete choice of what wallr should display.
///
/// A whole value rather than a list of changes: wallr has no rollback command,
/// so restoring means sending everything again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Settings {
    pub(crate) wallpaper: Option<PathBuf>,
    pub(crate) target: Target,
    pub(crate) scaling: ScalingMode,
}

/// The outputs a wallpaper is meant for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Target {
    #[default]
    AllMonitors,
    #[expect(dead_code, reason = "selected by monitor assignment, issue #9")]
    Monitors(BTreeSet<String>),
}

/// How the image is mapped onto an output, matching wallr's scaling modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
#[expect(dead_code, reason = "selected by the draft preview, issue #6")]
pub(crate) enum ScalingMode {
    #[default]
    Fill,
    Fit,
    Stretch,
    Center,
    Tile,
}
