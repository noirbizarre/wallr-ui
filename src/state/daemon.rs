//! What the daemon reports about itself and its monitors.

use std::fmt;
use std::path::PathBuf;

/// A wallr release number.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Version {
    pub(crate) major: u32,
    pub(crate) minor: u32,
    pub(crate) patch: u32,
}

impl fmt::Display for Version {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}.{}.{}", self.major, self.minor, self.patch)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Playback {
    Running,
    Paused,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Monitor {
    pub(crate) name: String,
    pub(crate) width: u32,
    pub(crate) height: u32,
    /// The newest history entry. Not called "current": wallr does not report
    /// what a monitor displays, and the two differ on a blanked monitor or with
    /// the history turned off.
    pub(crate) last_wallpaper: Option<PathBuf>,
}

/// What is known about the running daemon.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Daemon {
    /// `None` until learned: wallr only tells it when a monitor is connected.
    pub(crate) version: Option<Version>,
    pub(crate) playback: Option<Playback>,
    pub(crate) warning: Option<String>,
}

/// The outcome of one successful poll.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Report {
    pub(crate) playback: Playback,
    pub(crate) warning: Option<String>,
    /// `None` when this poll could not learn it, so the last known one stays.
    pub(crate) version: Option<Version>,
    /// `None` when this poll could not learn them, as above.
    pub(crate) monitors: Option<Vec<Monitor>>,
}
