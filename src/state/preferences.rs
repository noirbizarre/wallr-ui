//! wallr-ui's own preferences, which wallr knows nothing about.

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum ColorScheme {
    #[default]
    System,
    Light,
    Dark,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
// A file from an older release lacks the newer preferences.
#[serde(default)]
pub(crate) struct Preferences {
    pub(crate) color_scheme: ColorScheme,
    /// Off for users whose wallr hooks must not run for every wallpaper tried.
    pub(crate) preview_on_select: bool,
}

impl Default for Preferences {
    fn default() -> Self {
        Self {
            color_scheme: ColorScheme::default(),
            preview_on_select: true,
        }
    }
}
