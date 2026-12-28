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
    /// The frame rate limit of a video. `None` leaves wallr's own setting.
    pub(crate) fps: Option<u32>,
}

/// The outputs a wallpaper is meant for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Target {
    #[default]
    AllMonitors,
    Monitors(BTreeSet<String>),
}

/// How the image is mapped onto an output, matching wallr's scaling modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ScalingMode {
    #[default]
    Fill,
    Fit,
    Stretch,
    Center,
    Tile,
}

impl ScalingMode {
    /// In the order the controls list them.
    pub(crate) const ALL: [Self; 5] = [
        Self::Fill,
        Self::Fit,
        Self::Stretch,
        Self::Center,
        Self::Tile,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Fill => "Fill",
            Self::Fit => "Fit",
            Self::Stretch => "Stretch",
            Self::Center => "Center",
            Self::Tile => "Tile",
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn the_scaling_modes_are_listed_as_wallr_names_them() {
        assert_eq!(
            ScalingMode::ALL.map(ScalingMode::label),
            ["Fill", "Fit", "Stretch", "Center", "Tile"]
        );
    }
}
