//! What the daemon reports about itself and its monitors.

use std::fmt;
use std::path::PathBuf;
use std::time::SystemTime;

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

/// The oldest release with every command wallr-ui sends.
pub(crate) const MINIMUM_VERSION: Version = Version {
    major: 0,
    minor: 9,
    patch: 0,
};

/// The release that added shader files as transitions.
pub(crate) const CUSTOM_TRANSITIONS_SINCE: Version = Version {
    major: 0,
    minor: 13,
    patch: 0,
};

/// The latest time the daemon could not be used, kept once it is back.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Failure {
    pub(crate) reason: String,
    /// When it started, not when it was last seen.
    pub(crate) since: SystemTime,
    pub(crate) ongoing: bool,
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
