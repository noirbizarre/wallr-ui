//! The wallpapers the user can choose from, and how they are filtered.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::SystemTime;

/// The file types wallr displays.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Format {
    Png,
    Jpeg,
    Webp,
    Gif,
    Mp4,
    Webm,
    Mkv,
    Mov,
    Avi,
    M4v,
}

impl Format {
    /// `None` for a file wallr cannot display.
    pub(crate) fn of(path: &Path) -> Option<Self> {
        let extension = path.extension()?.to_str()?.to_ascii_lowercase();
        Some(match extension.as_str() {
            "png" => Self::Png,
            "jpg" | "jpeg" => Self::Jpeg,
            "webp" => Self::Webp,
            "gif" => Self::Gif,
            "mp4" => Self::Mp4,
            "webm" => Self::Webm,
            "mkv" => Self::Mkv,
            "mov" => Self::Mov,
            "avi" => Self::Avi,
            "m4v" => Self::M4v,
            _ => return None,
        })
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Png => "PNG",
            Self::Jpeg => "JPEG",
            Self::Webp => "WebP",
            Self::Gif => "GIF",
            Self::Mp4 => "MP4",
            Self::Webm => "WebM",
            Self::Mkv => "MKV",
            Self::Mov => "MOV",
            Self::Avi => "AVI",
            Self::M4v => "M4V",
        }
    }

    pub(crate) fn is_video(self) -> bool {
        matches!(
            self,
            Self::Mp4 | Self::Webm | Self::Mkv | Self::Mov | Self::Avi | Self::M4v
        )
    }
}

/// One file in the library.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Wallpaper {
    pub(crate) path: PathBuf,
    pub(crate) name: String,
    /// The library folder's name and the subfolders below it. Not the full
    /// path, or a search for the user's home would match everything.
    pub(crate) folder: String,
    pub(crate) format: Format,
    /// `None` for videos and unreadable images.
    pub(crate) dimensions: Option<(u32, u32)>,
    /// So that an edited file gets a new thumbnail on refresh.
    pub(crate) modified: Option<SystemTime>,
}

/// Something that went wrong, ready to be shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Problem {
    pub(crate) reason: String,
    pub(crate) help: String,
}

/// What the user typed and toggled to narrow the grid.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Filter {
    pub(crate) query: String,
    pub(crate) favourites_only: bool,
}

impl Filter {
    /// Every word of the query must be in the name or the folder.
    pub(crate) fn matches(&self, wallpaper: &Wallpaper, favourites: &BTreeSet<PathBuf>) -> bool {
        if self.favourites_only && !favourites.contains(&wallpaper.path) {
            return false;
        }
        let text = format!("{}/{}", wallpaper.folder, wallpaper.name).to_lowercase();
        self.query
            .to_lowercase()
            .split_whitespace()
            .all(|word| text.contains(word))
    }
}

/// What the library view shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Page {
    Loading,
    NoFolder,
    Unreadable,
    Empty,
    NoMatch,
    Grid,
}

/// The library as the views render it.
///
/// The collections are shared, because the state is copied and compared on
/// every change, including every poll of the daemon.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Library {
    /// A scan is running, or none has finished yet.
    pub(crate) scanning: bool,
    /// At least one scan has finished.
    pub(crate) scanned: bool,
    pub(crate) folders: Vec<PathBuf>,
    pub(crate) wallpapers: Arc<Vec<Wallpaper>>,
    /// Folders that could not be read.
    pub(crate) scan_problems: Arc<Vec<Problem>>,
    /// Why folders and favourites cannot be loaded or saved.
    pub(crate) settings_problem: Option<Problem>,
    pub(crate) favourites: Arc<BTreeSet<PathBuf>>,
    pub(crate) filter: Filter,
}

impl Library {
    pub(crate) fn page(&self) -> Page {
        if !self.wallpapers.is_empty() {
            let any = self
                .wallpapers
                .iter()
                .any(|wallpaper| self.filter.matches(wallpaper, &self.favourites));
            return if any { Page::Grid } else { Page::NoMatch };
        }
        // Keeping the last answer during a refresh avoids flashing a spinner.
        if !self.scanned {
            Page::Loading
        } else if self.folders.is_empty() {
            Page::NoFolder
        } else if !self.scan_problems.is_empty() {
            Page::Unreadable
        } else {
            Page::Empty
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    fn wallpaper(folder: &str, name: &str) -> Wallpaper {
        Wallpaper {
            path: PathBuf::from(format!("/home/me/{folder}/{name}")),
            name: name.into(),
            folder: folder.into(),
            format: Format::Png,
            dimensions: None,
            modified: None,
        }
    }

    fn library(wallpapers: Vec<Wallpaper>) -> Library {
        Library {
            scanned: true,
            folders: vec!["/walls".into()],
            wallpapers: Arc::new(wallpapers),
            ..Library::default()
        }
    }

    #[rstest]
    #[case::upper_case("a.JPG", Some(Format::Jpeg))]
    #[case::video("a.webm", Some(Format::Webm))]
    #[case::unsupported("a.svg", None)]
    #[case::no_extension("png", None)]
    fn only_formats_wallr_displays_are_recognised(
        #[case] name: &str,
        #[case] format: Option<Format>,
    ) {
        assert_eq!(Format::of(Path::new(name)), format);
    }

    #[rstest]
    #[case::name("LAKE", true)]
    #[case::folder("nature", true)]
    #[case::every_word("nature lake", true)]
    #[case::one_word_missing("nature city", false)]
    #[case::outside_the_library("home", false)]
    fn a_search_looks_at_names_and_folders(#[case] query: &str, #[case] expected: bool) {
        let filter = Filter {
            query: query.into(),
            favourites_only: false,
        };

        let found = filter.matches(&wallpaper("Walls/Nature", "lake.png"), &BTreeSet::new());

        assert_eq!(found, expected);
    }

    #[test]
    fn the_favourites_filter_hides_the_other_wallpapers() {
        let mut library = library(vec![wallpaper("w", "a.png")]);
        library.filter.favourites_only = true;
        assert_eq!(library.page(), Page::NoMatch);

        library.favourites = Arc::new([library.wallpapers[0].path.clone()].into());

        assert_eq!(library.page(), Page::Grid);
    }

    #[test]
    fn an_empty_library_says_why() {
        let mut state = Library::default();
        assert_eq!(state.page(), Page::Loading);

        state.scanned = true;
        assert_eq!(state.page(), Page::NoFolder);

        state.folders = vec!["/walls".into()];
        assert_eq!(state.page(), Page::Empty);

        state.scan_problems = Arc::new(vec![Problem {
            reason: "denied".into(),
            help: "allow".into(),
        }]);
        assert_eq!(state.page(), Page::Unreadable);
    }

    #[test]
    fn an_unreadable_folder_does_not_hide_the_others() {
        let mut library = library(vec![wallpaper("w", "a.png")]);
        library.scan_problems = Arc::new(vec![Problem {
            reason: "denied".into(),
            help: "allow".into(),
        }]);

        assert_eq!(library.page(), Page::Grid);
    }

    #[rstest]
    #[case("a.png", "PNG", false)]
    #[case("a.jpeg", "JPEG", false)]
    #[case("a.webp", "WebP", false)]
    #[case("a.gif", "GIF", false)]
    #[case("a.mp4", "MP4", true)]
    #[case("a.webm", "WebM", true)]
    #[case("a.mkv", "MKV", true)]
    #[case("a.mov", "MOV", true)]
    #[case("a.avi", "AVI", true)]
    #[case("a.m4v", "M4V", true)]
    fn each_format_has_a_label_and_is_a_still_or_a_video(
        #[case] name: &str,
        #[case] label: &str,
        #[case] video: bool,
    ) {
        let format = Format::of(Path::new(name)).unwrap();

        assert_eq!((format.label(), format.is_video()), (label, video));
    }
}
