//! The user's library folders and favourites, in `wallr-ui/library.json`.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::files;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Settings {
    /// `None` until the user changes the folders, so that the default keeps
    /// being worked out from their Pictures folder.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(crate) folders: Option<Vec<PathBuf>>,
    /// Kept for files that are gone, which may come back with their drive.
    #[serde(default)]
    pub(crate) favourites: BTreeSet<PathBuf>,
}

/// `var` looks up an environment variable.
pub(crate) fn settings_path(var: &dyn Fn(&str) -> Option<OsString>) -> Result<PathBuf> {
    let absolute = |name| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute("XDG_CONFIG_HOME")
        .or_else(|| absolute("HOME").map(|home| home.join(".config")))
        .map(|dir| dir.join("wallr-ui/library.json"))
        .ok_or(Error::NoConfigDir)
}

impl Settings {
    /// A missing file means nothing was changed yet.
    pub(crate) fn load(path: &Path) -> Result<Self> {
        let content = match std::fs::read(path) {
            Ok(content) => content,
            Err(error) if error.kind() == ErrorKind::NotFound => return Ok(Self::default()),
            Err(source) => {
                return Err(Error::Io {
                    path: path.display().to_string(),
                    source,
                });
            }
        };
        serde_json::from_slice(&content).map_err(|source| Error::InvalidLibrary {
            path: path.display().to_string(),
            source,
        })
    }

    pub(crate) fn save(&self, path: &Path) -> Result<()> {
        serde_json::to_vec_pretty(self)
            .map_err(std::io::Error::from)
            .and_then(|content| files::replace(path, &content))
            .map_err(|source| Error::LibraryNotSaved {
                path: path.display().to_string(),
                source,
            })
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn saved_folders_and_favourites_are_loaded_again() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wallr-ui/library.json");
        assert_eq!(Settings::load(&path).unwrap(), Settings::default());
        let settings = Settings {
            folders: Some(vec!["/walls".into()]),
            favourites: ["/walls/a.png".into()].into(),
        };

        settings.save(&path).unwrap();

        assert_eq!(Settings::load(&path).unwrap(), settings);
    }

    #[test]
    fn a_damaged_file_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("library.json");
        std::fs::write(&path, "{").unwrap();

        assert!(matches!(
            Settings::load(&path),
            Err(Error::InvalidLibrary { .. })
        ));
    }

    #[test]
    fn a_relative_config_home_is_ignored() {
        let path = settings_path(&|name| {
            Some(match name {
                "HOME" => "/home/me".into(),
                _ => "relative".into(),
            })
        });

        assert_eq!(
            path.unwrap(),
            PathBuf::from("/home/me/.config/wallr-ui/library.json")
        );
    }
}
