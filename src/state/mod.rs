//! What the UI knows, independent of how it is drawn or transported.
//!
//! No GTK, file or socket access belongs here: that is what lets the
//! preview/apply/save/cancel rules be tested without a display or a daemon.
//! `tests/architecture.rs` enforces it.

mod daemon;
mod library;
mod settings;
mod workflow;

pub(crate) use daemon::{Daemon, Monitor, Playback, Report, Version};
pub(crate) use library::{Filter, Format, Library, Page, Problem, Wallpaper};
pub(crate) use settings::ScalingMode;
pub(crate) use workflow::Workflow;

/// Everything the views render.
///
/// It lives as long as the main window. Only the persisted settings outlive it,
/// through wallr's configuration file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AppState {
    pub(crate) connection: Connection,
    pub(crate) daemon: Daemon,
    /// The connected outputs, as wallr reports them.
    pub(crate) monitors: Vec<Monitor>,
    /// The draft's wallpaper is the one selected in the library.
    pub(crate) workflow: Workflow,
    pub(crate) library: Library,
}

/// Whether the wallr daemon can be reached.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Connection {
    /// No answer yet. Distinct from unavailable so that no error flashes on
    /// screen while the first check is still running.
    #[default]
    Checking,
    Reachable,
    /// The daemon answers, but is too old for wallr-ui to rely on.
    Incompatible {
        reason: String,
        help: String,
    },
    /// Text rather than the error itself, so the state stays cloneable and
    /// does not depend on the integration layer.
    Unavailable {
        reason: String,
        help: String,
    },
}

impl AppState {
    /// Record a poll of a daemon that wallr-ui supports.
    pub(crate) fn daemon_answered(&mut self, report: Report) {
        self.connection = Connection::Reachable;
        self.daemon.playback = Some(report.playback);
        self.daemon.warning = report.warning;
        if let Some(version) = report.version {
            self.daemon.version = Some(version);
        }
        if let Some(monitors) = report.monitors {
            self.monitors = monitors;
        }
    }

    /// Record that the daemon cannot be reached.
    ///
    /// Everything it reported is forgotten, because the next daemon to answer
    /// may be another version with other monitors.
    pub(crate) fn daemon_lost(&mut self, reason: String, help: String) {
        self.connection = Connection::Unavailable { reason, help };
        self.daemon = Daemon::default();
        self.monitors.clear();
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    const VERSION: Version = Version {
        major: 0,
        minor: 13,
        patch: 0,
    };

    fn report() -> Report {
        Report {
            playback: Playback::Running,
            warning: None,
            version: Some(VERSION),
            monitors: Some(vec![Monitor {
                name: "DP-1".into(),
                width: 3840,
                height: 2160,
                last_wallpaper: None,
            }]),
        }
    }

    #[test]
    fn a_partial_report_keeps_the_last_known_values() {
        let mut state = AppState::default();
        state.daemon_answered(report());

        state.daemon_answered(Report {
            version: None,
            monitors: None,
            ..report()
        });

        assert_eq!(state.daemon.version, Some(VERSION));
        assert_eq!(state.monitors.len(), 1);
    }

    #[test]
    fn a_lost_daemon_is_forgotten() {
        let mut state = AppState::default();
        state.daemon_answered(report());

        state.daemon_lost("gone".into(), "start it".into());

        assert_eq!(state.daemon, Daemon::default());
        assert!(state.monitors.is_empty());
    }
}
