//! What the UI knows, independent of how it is drawn or transported.
//!
//! No GTK, file or socket access belongs here: that is what lets the
//! preview/apply/save/cancel rules be tested without a display or a daemon.
//! `tests/architecture.rs` enforces it.

mod daemon;
mod library;
mod preview;
mod save;
mod settings;
mod workflow;

pub(crate) use daemon::{Daemon, Monitor, Playback, Report, Version};
pub(crate) use library::{Filter, Format, Library, Page, Problem, Wallpaper};
pub(crate) use preview::{Action, Displayed, Preview};
pub(crate) use save::Save;
pub(crate) use settings::{ScalingMode, Settings, Target};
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
    pub(crate) preview: Preview,
    pub(crate) save: Save,
}

/// How the current draft can be cancelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Cancellation {
    /// Only the controls have to be reset.
    Reset,
    /// These settings have to be sent to wallr.
    Restore(Vec<Settings>),
    /// What the monitors displayed before is not known.
    Unknown,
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
    /// The settings to preview now, if the daemon can take them.
    pub(crate) fn next_preview(&self) -> Option<Settings> {
        if self.connection != Connection::Reachable {
            return None;
        }
        self.preview.next(self.workflow.draft()).cloned()
    }

    /// Whether the next preview or apply must first read what it replaces. Once
    /// something has been applied, Cancel returns to that instead.
    pub(crate) fn reads_previous(&self) -> bool {
        self.workflow.applied().is_none() && self.preview.needs_previous()
    }

    pub(crate) fn can_apply(&self) -> bool {
        self.connection == Connection::Reachable
            && self.preview.running().is_none()
            && self.workflow.draft().wallpaper.is_some()
            && self.workflow.has_unapplied_changes()
    }

    /// Start applying the draft. Returns what to send.
    pub(crate) fn begin_apply(&mut self) -> Option<Settings> {
        if !self.can_apply() {
            return None;
        }
        let draft = self.workflow.draft().clone();
        self.preview.begin_apply(draft.clone());
        Some(draft)
    }

    /// Record that wallr applied `sent`.
    pub(crate) fn apply_succeeded(&mut self, sent: Settings) {
        self.workflow.confirm_applied(sent.clone());
        self.preview.settle(Some(sent));
    }

    /// Whether a chosen wallpaper differs from what was last saved.
    pub(crate) fn has_unsaved_wallpaper(&self) -> bool {
        self.workflow.draft().wallpaper.is_some() && self.workflow.has_unsaved_changes()
    }

    /// Saving writes a file, so it needs no daemon and no Apply.
    pub(crate) fn can_save(&self) -> bool {
        !self.save.running
            // `wallpaper.default` is for every monitor.
            && self.workflow.draft().target == Target::AllMonitors
            && self.has_unsaved_wallpaper()
    }

    /// Start saving the draft. Returns what to write.
    pub(crate) fn begin_save(&mut self) -> Option<Settings> {
        if !self.can_save() {
            return None;
        }
        self.save.running = true;
        self.save.problem = None;
        Some(self.workflow.draft().clone())
    }

    /// Record that `written` reached the configuration file.
    pub(crate) fn save_succeeded(&mut self, written: Settings) {
        self.workflow.confirm_saved(written);
        self.save.running = false;
        self.save.count += 1;
    }

    pub(crate) fn save_failed(&mut self, problem: Problem) {
        self.save.running = false;
        self.save.problem = Some(problem);
    }

    /// What cancelling would take.
    pub(crate) fn cancellation(&self) -> Cancellation {
        // The monitors are as they were, so only the controls moved.
        if !self.preview.has_changed_monitors() {
            return Cancellation::Reset;
        }
        if let Some(applied) = self.workflow.applied() {
            return Cancellation::Restore(vec![applied.clone()]);
        }
        match self.preview.previous() {
            Some(previous) if !previous.is_empty() => Cancellation::Restore(
                previous
                    .iter()
                    // wallr refuses a monitor that is gone. An empty list means
                    // the monitors are not known, not that there are none.
                    .filter(|(name, _)| {
                        self.monitors.is_empty()
                            || self.monitors.iter().any(|monitor| monitor.name == *name)
                    })
                    // The history holds no scaling mode or frame rate.
                    .map(|(name, path)| Settings {
                        wallpaper: Some(path.clone()),
                        target: Target::Monitors([name.clone()].into()),
                        ..Settings::default()
                    })
                    .collect(),
            ),
            _ => Cancellation::Unknown,
        }
    }

    pub(crate) fn can_cancel(&self) -> bool {
        self.preview.running().is_none()
            && self.workflow.has_unapplied_changes()
            && match self.cancellation() {
                Cancellation::Reset => true,
                Cancellation::Restore(_) => self.connection == Connection::Reachable,
                Cancellation::Unknown => false,
            }
    }

    /// Start cancelling. Returns what to send, or `None` when there is nothing
    /// to send and the cancel is either done or not possible.
    pub(crate) fn begin_cancel(&mut self) -> Option<Vec<Settings>> {
        if !self.can_cancel() {
            return None;
        }
        match self.cancellation() {
            Cancellation::Restore(restore) => {
                self.preview.begin_cancel();
                Some(restore)
            }
            Cancellation::Reset => {
                let draft = self.workflow.draft().clone();
                self.cancel_succeeded(&draft);
                None
            }
            Cancellation::Unknown => None,
        }
    }

    /// Record that the monitors are back to what they displayed before
    /// `cancelled`, the draft the user cancelled.
    pub(crate) fn cancel_succeeded(&mut self, cancelled: &Settings) {
        let reset = self.workflow.discard_draft(cancelled);
        // An edit made during the cancel is still to be previewed.
        let shown = reset.then(|| self.workflow.draft().clone());
        self.preview.settle(shown);
    }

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
    fn a_draft_is_previewed_once_the_daemon_answers() {
        let mut state = AppState::default();
        state
            .workflow
            .edit(|draft| draft.wallpaper = Some("a.png".into()));
        assert_eq!(state.next_preview(), None);

        state.daemon_answered(report());

        assert_eq!(state.next_preview().as_ref(), Some(state.workflow.draft()));
    }

    #[test]
    fn a_lost_daemon_is_forgotten() {
        let mut state = AppState::default();
        state.daemon_answered(report());

        state.daemon_lost("gone".into(), "start it".into());

        assert_eq!(state.daemon, Daemon::default());
        assert!(state.monitors.is_empty());
    }

    fn choose(state: &mut AppState, name: &str) {
        state
            .workflow
            .edit(|draft| draft.wallpaper = Some(name.into()));
    }

    /// A state where `name` was chosen and previewed, replacing `before.png`.
    fn previewed(name: &str) -> AppState {
        let mut state = AppState::default();
        state.daemon_answered(report());
        preview(&mut state, name);
        state
    }

    fn preview(state: &mut AppState, name: &str) {
        choose(state, name);
        let draft = state.next_preview().unwrap();
        if state.reads_previous() {
            state.preview.remember_previous(vec![
                ("DP-1".into(), "before.png".into()),
                ("gone".into(), "other.png".into()),
            ]);
        }
        state.preview.begin(draft);
        state.preview.mark_changed();
        state.preview.succeeded();
    }

    fn problem() -> Problem {
        Problem {
            reason: "daemon is paused".into(),
            help: "resume it".into(),
        }
    }

    fn restored(monitor: &str, name: &str) -> Settings {
        Settings {
            wallpaper: Some(name.into()),
            target: Target::Monitors([monitor.to_owned()].into()),
            ..Settings::default()
        }
    }

    #[test]
    fn apply_commits_the_draft_and_leaves_nothing_pending() {
        let mut state = previewed("a.png");

        let sent = state.begin_apply().unwrap();
        assert!(!state.can_apply());
        assert!(!state.can_cancel());
        state.apply_succeeded(sent.clone());

        assert_eq!(state.workflow.applied(), Some(&sent));
        assert_eq!(state.workflow.persisted(), None);
        assert!(!state.can_apply());
        assert!(!state.can_cancel());
        assert_eq!(state.next_preview(), None);
    }

    #[test]
    fn saving_needs_no_daemon_and_does_not_apply() {
        let mut state = AppState::default();
        choose(&mut state, "a.png");

        let written = state.begin_save().unwrap();
        assert!(!state.can_save());
        state.save_succeeded(written.clone());

        assert_eq!(state.workflow.persisted(), Some(&written));
        assert_eq!(state.workflow.applied(), None);
        assert_eq!(state.save.count, 1);
        assert!(!state.can_save());
    }

    #[test]
    fn preview_and_apply_leave_the_settings_unsaved() {
        let mut state = previewed("a.png");
        let sent = state.begin_apply().unwrap();
        state.apply_succeeded(sent);

        assert_eq!(state.workflow.persisted(), None);
        assert!(state.can_save());
    }

    #[test]
    fn a_choice_for_some_monitors_is_not_saved_as_the_default() {
        let mut state = AppState::default();
        choose(&mut state, "a.png");
        state
            .workflow
            .edit(|draft| draft.target = Target::Monitors(["DP-1".into()].into()));

        assert_eq!(state.begin_save(), None);
    }

    #[test]
    fn a_failed_save_can_be_retried() {
        let mut state = AppState::default();
        choose(&mut state, "a.png");
        state.begin_save().unwrap();

        state.save_failed(problem());

        assert_eq!(state.save.problem, Some(problem()));
        assert_eq!(state.workflow.persisted(), None);
        assert!(state.can_save());
    }

    #[test]
    fn an_edit_made_during_a_save_stays_unsaved() {
        let mut state = AppState::default();
        choose(&mut state, "a.png");
        let written = state.begin_save().unwrap();
        choose(&mut state, "b.png");

        state.save_succeeded(written);

        assert!(state.can_save());
    }

    #[test]
    fn a_failed_apply_is_not_recorded() {
        let mut state = previewed("a.png");
        state.begin_apply().unwrap();

        state.preview.failed(problem());

        assert_eq!(state.workflow.applied(), None);
        assert!(state.can_apply());
        assert_eq!(state.preview.problem(), Some((Action::Apply, &problem())));
    }

    #[test]
    fn cancel_after_an_apply_restores_the_applied_settings() {
        let mut state = previewed("a.png");
        let applied = state.begin_apply().unwrap();
        state.apply_succeeded(applied.clone());
        preview(&mut state, "b.png");

        let restore = state.begin_cancel().unwrap();
        state.cancel_succeeded(&state.workflow.draft().clone());

        assert_eq!(restore, std::slice::from_ref(&applied));
        assert_eq!(state.workflow.draft(), &applied);
        assert_eq!(state.next_preview(), None);
    }

    #[test]
    fn cancel_before_any_apply_restores_each_connected_monitor() {
        let mut state = previewed("a.png");
        preview(&mut state, "b.png");

        let restore = state.begin_cancel().unwrap();
        state.cancel_succeeded(&state.workflow.draft().clone());

        assert_eq!(restore, [restored("DP-1", "before.png")]);
        assert_eq!(state.workflow.draft(), &Settings::default());
        assert!(!state.can_cancel());
    }

    #[test]
    fn a_failed_cancel_keeps_the_draft() {
        let mut state = previewed("a.png");
        state.begin_cancel().unwrap();

        state.preview.failed(problem());

        assert_eq!(state.workflow.draft().wallpaper, Some("a.png".into()));
        assert!(state.can_cancel());
        assert_eq!(state.preview.problem(), Some((Action::Cancel, &problem())));
    }

    #[test]
    fn a_draft_edited_during_a_cancel_is_previewed_after_it() {
        let mut state = previewed("a.png");
        let cancelled = state.workflow.draft().clone();
        state.begin_cancel().unwrap();
        choose(&mut state, "c.png");

        state.cancel_succeeded(&cancelled);

        assert_eq!(state.next_preview().as_ref(), Some(state.workflow.draft()));
        assert!(state.reads_previous());
    }

    #[test]
    fn a_draft_that_never_reached_the_monitors_is_cancelled_without_a_request() {
        let mut state = AppState::default();
        choose(&mut state, "a.png");

        assert_eq!(state.begin_cancel(), None);

        assert_eq!(state.workflow.draft(), &Settings::default());
    }

    #[test]
    fn cancel_is_not_possible_when_the_previous_wallpapers_are_unknown() {
        let mut state = AppState::default();
        state.daemon_answered(report());
        choose(&mut state, "a.png");
        state.preview.remember_previous(Vec::new());
        state.preview.mark_changed();

        assert_eq!(state.cancellation(), Cancellation::Unknown);
        assert!(!state.can_cancel());
    }
}
