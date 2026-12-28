//! Replaces the files wallr-ui writes without ever leaving half of one.

use std::ffi::OsString;
use std::io::Write;
use std::path::{Path, PathBuf};

/// Where wallr-ui's own files go. A relative value is ignored, as the XDG
/// specification asks. `var` looks up an environment variable.
pub(crate) fn config_dir(var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    let absolute = |name| var(name).map(PathBuf::from).filter(|p| p.is_absolute());
    absolute("XDG_CONFIG_HOME").or_else(|| absolute("HOME").map(|home| home.join(".config")))
}

/// Replace the content of `path` in one step, so that a crash never leaves a
/// truncated file.
pub(crate) fn replace(path: &Path, content: &[u8]) -> std::io::Result<()> {
    // Through a link, as dotfile managers use, rather than replacing it.
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let dir = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(dir)?;
    let name = path.file_name().unwrap_or_default().to_string_lossy();
    // In the same folder, because a rename cannot cross filesystems.
    let temporary = dir.join(format!(".{name}.{}", std::process::id()));
    let written = std::fs::File::create(&temporary)
        .and_then(|mut file| {
            // Before the content, so that a private file is never readable by
            // others, not even briefly.
            if let Ok(existing) = std::fs::metadata(&path) {
                file.set_permissions(existing.permissions())?;
            }
            file.write_all(content)?;
            file.sync_all()
        })
        .and_then(|()| std::fs::rename(&temporary, &path));
    if written.is_err() {
        // Best effort: the first error is the one worth reporting.
        let _ = std::fs::remove_file(&temporary);
    }
    written
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::PermissionsExt;

    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_replaced_file_keeps_its_permissions() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("file");
        std::fs::write(&path, "old").unwrap();
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600)).unwrap();

        replace(&path, b"new").unwrap();

        let mode = std::fs::metadata(&path).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        assert_eq!(std::fs::read(&path).unwrap(), b"new");
    }

    #[test]
    fn a_linked_file_stays_a_link() {
        let dir = tempfile::tempdir().unwrap();
        let target = dir.path().join("target");
        let link = dir.path().join("link");
        std::fs::write(&target, "old").unwrap();
        std::os::unix::fs::symlink(&target, &link).unwrap();

        replace(&link, b"new").unwrap();

        assert!(link.is_symlink());
        assert_eq!(std::fs::read(&target).unwrap(), b"new");
    }

    #[test]
    fn a_failed_replacement_leaves_no_temporary_file() {
        let dir = tempfile::tempdir().unwrap();
        // A folder cannot be replaced by a file.
        let path = dir.path().join("folder");
        std::fs::create_dir(&path).unwrap();

        assert!(replace(&path, b"new").is_err());

        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
    }
}
