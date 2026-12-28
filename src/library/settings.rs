//! The user's library folders and favourites, in `wallr-ui/library.json`.

use std::collections::BTreeSet;
use std::ffi::OsString;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};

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

    /// Replace the file in one step, so that a crash never leaves half of it.
    pub(crate) fn save(&self, path: &Path) -> Result<()> {
        self.write(path).map_err(|source| Error::LibraryNotSaved {
            path: path.display().to_string(),
            source,
        })
    }

    fn write(&self, path: &Path) -> std::io::Result<()> {
        // Through a link, as dotfile managers use, rather than replacing it.
        let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
        let dir = path.parent().unwrap_or(Path::new("."));
        std::fs::create_dir_all(dir)?;
        let temporary = dir.join(format!(".library.json.{}", std::process::id()));
        let mut file = std::fs::File::create(&temporary)?;
        let written = serde_json::to_vec_pretty(self)
            .map_err(std::io::Error::from)
            .and_then(|content| file.write_all(&content))
            .and_then(|()| file.sync_all())
            .and_then(|()| std::fs::rename(&temporary, &path));
        if written.is_err() {
            // Best effort: the first error is the one worth reporting.
            let _ = std::fs::remove_file(&temporary);
        }
        written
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
    fn a_linked_file_stays_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("dotfiles.json");
        let link = dir.path().join("library.json");
        std::fs::write(&target, "{}").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        Settings::default().save(&link).unwrap();

        assert!(link.is_symlink());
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
