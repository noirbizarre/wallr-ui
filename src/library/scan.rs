//! Finds the wallpapers in the library folders.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use super::thumbnail::dimensions;
use crate::error::{Error, Result};
use crate::state::{Format, Wallpaper};

/// The outcome of looking through every folder.
pub(crate) struct Scan {
    pub(crate) wallpapers: Vec<Wallpaper>,
    /// One per folder that could not be read; the others are still listed.
    pub(crate) problems: Vec<Error>,
}

/// The folder used until the user chooses their own: `Wallpapers` in the
/// Pictures folder, else the Pictures folder.
///
/// `None` without a Pictures folder. One set to the home folder counts as
/// none, because that is how XDG turns it off, and scanning a whole home
/// would take very long.
pub(crate) fn default_folder(pictures: Option<&Path>, home: &Path) -> Option<PathBuf> {
    let pictures = pictures.filter(|path| *path != home && path.is_dir())?;
    let wallpapers = pictures.join("Wallpapers");
    Some(if wallpapers.is_dir() {
        wallpapers
    } else {
        pictures.to_path_buf()
    })
}

/// Look through `folders` and their subfolders, skipping hidden entries.
pub(crate) fn scan(folders: &[PathBuf]) -> Scan {
    let mut scan = Scan {
        wallpapers: Vec::new(),
        problems: Vec::new(),
    };
    // Folders may overlap, and a file must be listed once.
    let mut seen = BTreeSet::new();
    for root in folders {
        let label = root.file_name().map_or_else(
            || root.display().to_string(),
            |name| name.to_string_lossy().into_owned(),
        );
        // A list rather than recursion, so depth cannot exhaust the stack.
        let mut pending = vec![root.clone()];
        while let Some(dir) = pending.pop() {
            if let Err(error) = read(&dir, root, &label, &mut pending, &mut seen, &mut scan) {
                scan.problems.push(error);
            }
        }
    }
    scan.wallpapers
        .sort_by_cached_key(|w| (w.folder.to_lowercase(), w.name.to_lowercase()));
    scan
}

fn read(
    dir: &Path,
    root: &Path,
    label: &str,
    pending: &mut Vec<PathBuf>,
    seen: &mut BTreeSet<PathBuf>,
    scan: &mut Scan,
) -> Result<()> {
    let unreadable = |source| Error::UnreadableFolder {
        path: dir.display().to_string(),
        source,
    };
    for entry in std::fs::read_dir(dir).map_err(unreadable)? {
        let entry = entry.map_err(unreadable)?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let Ok(kind) = entry.file_type() else {
            continue;
        };
        // `file_type` does not follow links, so a link to a parent folder is
        // never descended into and cannot loop.
        if kind.is_dir() {
            pending.push(path);
            continue;
        }
        let Some(format) = Format::of(&path) else {
            continue;
        };
        // Follows links, so that linked wallpapers are listed. A broken link
        // or a link to a folder is not a file.
        let Ok(metadata) = std::fs::metadata(&path) else {
            continue;
        };
        if !metadata.is_file() || !seen.insert(path.clone()) {
            continue;
        }
        let below = dir.strip_prefix(root).unwrap_or(Path::new(""));
        let folder = Path::new(label).join(below);
        scan.wallpapers.push(Wallpaper {
            dimensions: (!format.is_video())
                .then(|| dimensions(&path).ok())
                .flatten(),
            modified: metadata.modified().ok(),
            folder: folder.to_string_lossy().trim_end_matches('/').to_owned(),
            name,
            format,
            path,
        });
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use std::os::unix::fs::symlink;

    use pretty_assertions::assert_eq;

    use super::*;

    fn touch(path: &Path) {
        std::fs::create_dir_all(path.parent().unwrap()).unwrap();
        std::fs::write(path, b"not really an image").unwrap();
    }

    fn names(scan: &Scan) -> Vec<(&str, &str)> {
        scan.wallpapers
            .iter()
            .map(|w| (w.folder.as_str(), w.name.as_str()))
            .collect()
    }

    #[test]
    fn subfolders_are_scanned_and_other_files_are_left_out() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Walls");
        for file in ["b.png", "Nature/a.mp4", "notes.txt", ".hidden/c.png"] {
            touch(&root.join(file));
        }

        let scan = scan(&[root]);

        assert_eq!(
            names(&scan),
            [("Walls", "b.png"), ("Walls/Nature", "a.mp4")]
        );
        assert!(scan.problems.is_empty());
    }

    #[test]
    fn a_link_to_a_parent_folder_does_not_loop() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Walls");
        touch(&root.join("a.png"));
        symlink(&root, root.join("again")).unwrap();
        symlink(root.join("a.png"), root.join("linked.png")).unwrap();

        let scan = scan(&[root]);

        assert_eq!(names(&scan), [("Walls", "a.png"), ("Walls", "linked.png")]);
    }

    #[test]
    fn overlapping_folders_list_a_file_once() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("Walls");
        touch(&root.join("Nature/a.png"));

        let scan = scan(&[root.clone(), root.join("Nature")]);

        assert_eq!(scan.wallpapers.len(), 1);
    }

    #[test]
    fn a_missing_folder_is_reported_and_the_others_are_listed() {
        let dir = tempfile::tempdir().unwrap();
        touch(&dir.path().join("a.png"));

        let scan = scan(&[dir.path().join("gone"), dir.path().to_path_buf()]);

        assert_eq!(scan.wallpapers.len(), 1);
        assert!(matches!(
            scan.problems[..],
            [Error::UnreadableFolder { .. }]
        ));
    }

    #[test]
    fn the_wallpapers_folder_is_preferred_to_the_pictures_folder() {
        let home = tempfile::tempdir().unwrap();
        let pictures = home.path().join("Pictures");
        assert_eq!(default_folder(Some(&pictures), home.path()), None);
        std::fs::create_dir(&pictures).unwrap();
        assert_eq!(
            default_folder(Some(&pictures), home.path()),
            Some(pictures.clone())
        );

        std::fs::create_dir(pictures.join("Wallpapers")).unwrap();

        assert_eq!(
            default_folder(Some(&pictures), home.path()),
            Some(pictures.join("Wallpapers"))
        );
    }

    #[test]
    fn a_pictures_folder_turned_off_is_not_scanned() {
        let home = tempfile::tempdir().unwrap();

        assert_eq!(default_folder(Some(home.path()), home.path()), None);
    }
}
