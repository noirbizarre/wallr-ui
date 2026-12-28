//! Reads and saves wallr-ui's preferences, in `wallr-ui/preferences.json`.
//!
//! Everything here blocks, so call it off the main loop.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};
use crate::files;
use crate::state::Preferences;

/// `var` looks up an environment variable.
pub(crate) fn path(var: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf> {
    files::config_dir(var)
        .map(|dir| dir.join("wallr-ui/preferences.json"))
        .ok_or(Error::NoConfigDir)
}

/// A missing file means nothing was changed yet.
pub(crate) fn load(path: &Path) -> Result<Preferences> {
    let content = match std::fs::read(path) {
        Ok(content) => content,
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Preferences::default()),
        Err(source) => {
            return Err(Error::Io {
                path: path.display().to_string(),
                source,
            });
        }
    };
    serde_json::from_slice(&content).map_err(|source| Error::InvalidPreferences {
        path: path.display().to_string(),
        source,
    })
}

pub(crate) fn save(preferences: Preferences, path: &Path) -> Result<()> {
    serde_json::to_vec_pretty(&preferences)
        .map_err(std::io::Error::from)
        .and_then(|content| files::replace(path, &content))
        .map_err(|source| Error::PreferencesNotSaved {
            path: path.display().to_string(),
            source,
        })
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::state::ColorScheme;

    #[test]
    fn saved_preferences_are_loaded_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wallr-ui/preferences.json");
        assert_eq!(load(&path).unwrap(), Preferences::default());
        let preferences = Preferences {
            color_scheme: ColorScheme::Dark,
            preview_on_select: false,
        };

        save(preferences, &path).unwrap();

        assert_eq!(load(&path).unwrap(), preferences);
    }

    #[test]
    fn a_missing_preference_keeps_its_default() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        std::fs::write(&path, r#"{"color_scheme":"light"}"#).unwrap();

        assert!(load(&path).unwrap().preview_on_select);
    }

    #[test]
    fn a_damaged_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("preferences.json");
        std::fs::write(&path, "{").unwrap();

        assert!(matches!(load(&path), Err(Error::InvalidPreferences { .. })));
    }
}
