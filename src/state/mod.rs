//! What the UI knows, independent of how it is drawn or transported.
//!
//! No GTK, file or socket access belongs here: that is what lets the
//! preview/apply/save/cancel rules be tested without a display or a daemon.
//! `tests/architecture.rs` enforces it.

mod daemon;
mod effects;
mod library;
mod plan;
mod preferences;
mod preview;
mod save;
mod settings;
mod transition;
mod workflow;

use std::collections::BTreeSet;
use std::path::PathBuf;
use std::time::SystemTime;

pub(crate) use daemon::{
    CUSTOM_TRANSITIONS_SINCE, Daemon, Failure, MINIMUM_VERSION, Monitor, Playback, Report, Version,
};
pub(crate) use effects::{ImageEffect, ImageEffects, Values};
pub(crate) use library::{Filter, Format, Library, Page, Problem, Wallpaper};
pub(crate) use plan::Request;
pub(crate) use preferences::{ColorScheme, Preferences};
pub(crate) use preview::{Action, Displayed, Preview};
pub(crate) use save::Save;
pub(crate) use settings::{Choice, ScalingMode, Settings, Target};
pub(crate) use transition::{BUILT_IN, Direction, Easing, MAX_DURATION_MS, Parameter, Transition};
pub(crate) use workflow::Workflow;

/// Everything the views render.
///
/// It lives as long as the main window. Only the persisted settings outlive it,
/// through wallr's configuration file.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct AppState {
    pub(crate) connection: Connection,
    pub(crate) daemon: Daemon,
    /// Where the daemon was last looked for. `None` when it cannot be worked
    /// out.
    pub(crate) socket: Option<PathBuf>,
    pub(crate) last_failure: Option<Failure>,
    pub(crate) preferences: Preferences,
    /// Until then, a change would be overwritten by what is read.
    pub(crate) preferences_loaded: bool,
    /// Why the preferences were not read or saved.
    pub(crate) preferences_problem: Option<Problem>,
    /// The connected outputs, as wallr reports them.
    pub(crate) monitors: Vec<Monitor>,
    /// The monitors the controls and the library change.
    pub(crate) target: Target,
    /// The target of the latest edit, whose wallpaper an apply takes the theme
    /// from.
    pub(crate) last_edited: Target,
    /// The draft's choice for [`AppState::target`] is the one selected in the
    /// library.
    pub(crate) workflow: Workflow,
    pub(crate) library: Library,
    pub(crate) preview: Preview,
    pub(crate) save: Save,
    pub(crate) effects: ImageEffects,
    /// The names of the user's shader transitions.
    pub(crate) custom_transitions: Vec<String>,
}

/// What a save has to write.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Saving {
    /// `None` when no chosen wallpaper is unsaved, so that the wallpaper
    /// settings of the file are left alone.
    pub(crate) settings: Option<Settings>,
    /// The connected monitors, whose own wallpaper in the file the settings
    /// replace.
    pub(crate) connected: Vec<String>,
    pub(crate) effects: Vec<(ImageEffect, f64)>,
}

/// How the current draft can be cancelled.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Cancellation {
    /// Only the controls have to be reset.
    Reset,
    /// These requests have to be sent to wallr.
    Restore(Vec<Request>),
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
    /// The choice the controls show: that of the first targeted monitor.
    pub(crate) fn choice(&self) -> &Choice {
        let draft = self.workflow.draft();
        match &self.target {
            Target::AllMonitors => &draft.all,
            Target::Monitors(names) => names.first().map_or(&draft.all, |name| draft.on(name)),
        }
    }

    /// Change the choice of the targeted monitors.
    pub(crate) fn edit(&mut self, change: impl Fn(&mut Choice)) {
        let target = self.target.clone();
        let before = self.workflow.draft().clone();
        self.workflow.edit(|draft| draft.edit(&target, change));
        if *self.workflow.draft() != before {
            self.last_edited = target;
        }
    }

    /// Target one monitor more or less. Without any left, all are targeted.
    pub(crate) fn select_monitor(&mut self, name: &str, selected: bool) {
        let mut names = match &self.target {
            Target::AllMonitors => BTreeSet::new(),
            Target::Monitors(names) => names.clone(),
        };
        if selected {
            names.insert(name.to_owned());
        } else {
            names.remove(name);
        }
        self.target = if names.is_empty() {
            Target::AllMonitors
        } else {
            Target::Monitors(names)
        };
    }

    /// The requests to preview now, if the daemon can take them.
    pub(crate) fn next_preview(&self) -> Option<Vec<Request>> {
        if self.connection != Connection::Reachable || !self.preferences.preview_on_select {
            return None;
        }
        let requests = self.preview.next(self.workflow.draft(), &self.monitors);
        (!requests.is_empty()).then_some(requests)
    }

    /// Whether the monitors display the whole draft.
    pub(crate) fn previews_draft(&self) -> bool {
        self.preview.running().is_none()
            && self.preview.problem().is_none()
            && self
                .preview
                .next(self.workflow.draft(), &self.monitors)
                .is_empty()
    }

    /// Whether the next preview or apply must first read what it replaces. Once
    /// something has been applied to every monitor, Cancel returns to that
    /// instead.
    pub(crate) fn reads_previous(&self) -> bool {
        let applied = self.workflow.applied();
        applied.is_none_or(|settings| settings.all.wallpaper.is_none())
            && self.preview.needs_previous()
    }

    pub(crate) fn can_apply(&self) -> bool {
        self.connection == Connection::Reachable
            && self.preview.running().is_none()
            && self.workflow.draft().has_wallpaper()
            && self.workflow.has_unapplied_changes()
    }

    /// Start applying the draft. Returns the draft, which
    /// [`AppState::apply_succeeded`] takes, and the requests to send.
    pub(crate) fn begin_apply(&mut self) -> Option<(Settings, Vec<Request>)> {
        if !self.can_apply() {
            return None;
        }
        let draft = self.workflow.draft().clone();
        let nothing = Settings::default();
        let applied = self.workflow.applied().unwrap_or(&nothing);
        let mut requests =
            plan::changes(&draft, &[applied, self.preview.attempted()], &self.monitors);
        // wallr generates the theme from the last wallpaper that asks for one,
        // so only the last edited one does.
        requests.sort_by_key(|request| {
            request
                .monitor
                .as_deref()
                .is_some_and(|name| self.last_edited.contains(name))
        });
        if let Some(last) = requests.last_mut() {
            last.theme = true;
        }
        self.preview.begin(Action::Apply, requests.clone());
        Some((draft, requests))
    }

    /// What playing the transition on the targeted monitors takes.
    fn replay_requests(&self) -> Vec<Request> {
        let draft = self.workflow.draft();
        let request = |name: Option<&str>, choice: &Choice| Request {
            transition: draft.transition.clone(),
            blank: true,
            ..Request::new(name, choice)
        };
        let targeted: Vec<_> = self
            .monitors
            .iter()
            .filter(|monitor| self.target.contains(&monitor.name))
            .collect();
        let alike = targeted.iter().all(|m| *draft.on(&m.name) == draft.all);
        if self.target == Target::AllMonitors && alike {
            let all = draft.all.wallpaper.is_some();
            return all.then(|| request(None, &draft.all)).into_iter().collect();
        }
        targeted
            .into_iter()
            .filter(|monitor| draft.on(&monitor.name).wallpaper.is_some())
            .map(|monitor| request(Some(&monitor.name), draft.on(&monitor.name)))
            .collect()
    }

    /// wallr refuses a wallpaper while paused, which would leave the blanked
    /// monitors black.
    pub(crate) fn can_replay(&self) -> bool {
        self.connection == Connection::Reachable
            && self.daemon.playback != Some(Playback::Paused)
            && self.preview.running().is_none()
            && !self.replay_requests().is_empty()
    }

    /// Start playing the transition. Returns what to send.
    pub(crate) fn begin_replay(&mut self) -> Option<Vec<Request>> {
        if !self.can_replay() {
            return None;
        }
        let requests = self.replay_requests();
        self.preview.begin(Action::Preview, requests.clone());
        Some(requests)
    }

    /// Record how one request in flight went. `changed` says whether the
    /// monitors changed, or may have.
    pub(crate) fn answered(&mut self, request: &Request, changed: bool, problem: Option<Problem>) {
        if problem.is_none() && self.preview.running() == Some(Action::Apply) {
            self.workflow
                .confirm_applied_on(request.monitor.as_deref(), request.choice.clone());
        }
        self.preview
            .answered(request.monitor.as_deref(), changed, problem);
    }

    /// Record that one request in flight never reached wallr.
    pub(crate) fn not_sent(&mut self, request: &Request, problem: Problem) {
        self.preview.not_sent(request.monitor.as_deref(), problem);
    }

    /// Record that every request in flight has been answered.
    pub(crate) fn finish(&mut self) {
        self.preview.finish();
    }

    /// Record that wallr applied `sent`.
    pub(crate) fn apply_succeeded(&mut self, sent: Settings) {
        self.workflow.confirm_applied(sent);
        self.preview.settle();
    }

    /// Whether a chosen wallpaper differs from what was last saved.
    pub(crate) fn has_unsaved_wallpaper(&self) -> bool {
        self.workflow.draft().has_wallpaper() && self.workflow.has_unsaved_changes()
    }

    /// Saving writes a file, so it needs no daemon and no Apply.
    pub(crate) fn can_save(&self) -> bool {
        !self.save.running && self.has_unsaved_changes()
    }

    /// Whether a save would write something.
    pub(crate) fn has_unsaved_changes(&self) -> bool {
        self.has_unsaved_wallpaper() || self.effects.has_changes()
    }

    /// Start saving the draft.
    pub(crate) fn begin_save(&mut self) -> Option<Saving> {
        if !self.can_save() {
            return None;
        }
        let settings = self
            .has_unsaved_wallpaper()
            .then(|| self.workflow.draft().clone());
        self.save.running = true;
        self.save.problem = None;
        self.save.reload_problem = None;
        Some(Saving {
            settings,
            connected: self.monitors.iter().map(|m| m.name.clone()).collect(),
            effects: self.effects.changes(),
        })
    }

    /// Record that `written` reached the configuration file.
    pub(crate) fn save_succeeded(&mut self, written: Saving) {
        if let Some(settings) = written.settings {
            self.workflow.confirm_saved(settings);
        }
        self.effects.saved(&written.effects);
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
        if self.preview.touched().is_empty() {
            return Cancellation::Reset;
        }
        plan::restore(
            self.workflow.applied(),
            self.preview.previous(),
            self.preview.touched(),
            &self.monitors,
        )
        .map_or(Cancellation::Unknown, Cancellation::Restore)
    }

    pub(crate) fn can_cancel(&self) -> bool {
        self.effects.has_changes() || self.can_cancel_wallpapers()
    }

    fn can_cancel_wallpapers(&self) -> bool {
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
    pub(crate) fn begin_cancel(&mut self) -> Option<Vec<Request>> {
        // Unsaved image effects never reached wallr, so dropping them is enough.
        self.effects.discard();
        if !self.can_cancel_wallpapers() {
            return None;
        }
        match self.cancellation() {
            Cancellation::Restore(requests) => {
                self.preview.begin(Action::Cancel, requests.clone());
                Some(requests)
            }
            Cancellation::Reset => {
                let draft = self.workflow.draft().clone();
                self.workflow.discard_draft(&draft);
                self.preview.settle_on(self.workflow.draft());
                None
            }
            Cancellation::Unknown => None,
        }
    }

    /// Record that the monitors are back to what they displayed before
    /// `cancelled`, the draft the user cancelled. `restored` is what was sent.
    pub(crate) fn cancel_succeeded(&mut self, cancelled: &Settings, restored: &[Request]) {
        // An edit made during the cancel differs from what was restored, so it
        // is previewed next.
        self.workflow.discard_draft(cancelled);
        self.preview.restored(restored);
        self.preview.settle();
    }

    /// Record a poll of a daemon that wallr-ui supports.
    pub(crate) fn daemon_answered(&mut self, report: Report) {
        self.connection = Connection::Reachable;
        if let Some(failure) = &mut self.last_failure {
            failure.ongoing = false;
        }
        self.daemon.playback = Some(report.playback);
        self.daemon.warning = report.warning;
        if let Some(version) = report.version {
            self.daemon.version = Some(version);
        }
        if let Some(monitors) = report.monitors {
            for old in &self.monitors {
                if !monitors.iter().any(|monitor| monitor.name == old.name) {
                    self.preview.disconnected(&old.name);
                }
            }
            for monitor in &monitors {
                self.preview.connected(&monitor.name);
            }
            self.monitors = monitors;
        }
    }

    /// Record that the daemon cannot be reached.
    ///
    /// Everything it reported is forgotten, because the next daemon to answer
    /// may be another version with other monitors.
    pub(crate) fn daemon_lost(&mut self, reason: String, help: String) {
        // Every poll of an outage comes here: keep when it started.
        let known = self
            .last_failure
            .as_ref()
            .is_some_and(|failure| failure.ongoing && failure.reason == reason);
        if !known {
            self.last_failure = Some(Failure {
                reason: reason.clone(),
                since: SystemTime::now(),
                ongoing: true,
            });
        }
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

    fn monitor(name: &str) -> Monitor {
        Monitor {
            name: name.into(),
            width: 3840,
            height: 2160,
            last_wallpaper: None,
        }
    }

    fn report_of(names: &[&str]) -> Report {
        Report {
            monitors: Some(names.iter().map(|name| monitor(name)).collect()),
            ..report()
        }
    }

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

    fn choice(name: &str) -> Choice {
        Choice {
            wallpaper: Some(name.into()),
            ..Choice::default()
        }
    }

    fn choose(state: &mut AppState, name: &str) {
        state.edit(|choice| choice.wallpaper = Some(name.into()));
    }

    fn choose_on(state: &mut AppState, monitor: &str, name: &str) {
        state.target = Target::Monitors([monitor.to_owned()].into());
        choose(state, name);
    }

    /// Answer every request in flight, failing those for `refused`.
    fn answer(state: &mut AppState, refused: Option<&str>) {
        for request in state.preview.requests().to_vec() {
            let failure =
                (request.monitor.as_deref() == refused && refused.is_some()).then(problem);
            state.answered(&request, failure.is_none(), failure);
        }
        state.finish();
    }

    /// Preview the draft, replacing `before.png`.
    fn send(state: &mut AppState) -> Vec<Request> {
        let requests = state.next_preview().unwrap();
        if state.reads_previous() {
            state.preview.remember_previous(vec![
                ("DP-1".into(), "before.png".into()),
                ("DP-2".into(), "second.png".into()),
                ("gone".into(), "other.png".into()),
            ]);
        }
        state.preview.begin(Action::Preview, requests.clone());
        answer(state, None);
        requests
    }

    /// A state with these monitors, where `name` was chosen and previewed.
    fn previewed_on(monitors: &[&str], name: &str) -> AppState {
        let mut state = AppState::default();
        state.daemon_answered(report_of(monitors));
        choose(&mut state, name);
        send(&mut state);
        state
    }

    fn previewed(name: &str) -> AppState {
        previewed_on(&["DP-1"], name)
    }

    fn apply(state: &mut AppState) -> Vec<Request> {
        let (sent, requests) = state.begin_apply().unwrap();
        answer(state, None);
        state.apply_succeeded(sent);
        requests
    }

    fn cancel(state: &mut AppState) -> Vec<Request> {
        let cancelled = state.workflow.draft().clone();
        let requests = state.begin_cancel().unwrap();
        answer(state, None);
        state.cancel_succeeded(&cancelled, &requests);
        requests
    }

    fn problem() -> Problem {
        Problem {
            reason: "daemon is paused".into(),
            help: "resume it".into(),
        }
    }

    #[test]
    fn a_draft_is_previewed_once_the_daemon_answers() {
        let mut state = AppState::default();
        choose(&mut state, "a.png");
        assert_eq!(state.next_preview(), None);

        state.daemon_answered(report());

        assert_eq!(
            state.next_preview(),
            Some(vec![Request::new(None, &choice("a.png"))])
        );
    }

    #[test]
    fn a_lost_daemon_is_forgotten() {
        let mut state = AppState::default();
        state.daemon_answered(report());

        state.daemon_lost("gone".into(), "start it".into());

        assert_eq!(state.daemon, Daemon::default());
        assert!(state.monitors.is_empty());
    }

    #[test]
    fn selecting_monitors_sends_nothing() {
        let mut state = previewed_on(&["DP-1", "DP-2"], "a.png");

        state.select_monitor("DP-2", true);

        assert_eq!(state.next_preview(), None);
        assert_eq!(state.choice(), &choice("a.png"));
        state.select_monitor("DP-2", false);
        assert_eq!(state.target, Target::AllMonitors);
    }

    #[test]
    fn a_wallpaper_for_one_monitor_is_sent_to_it_only() {
        let mut state = previewed_on(&["DP-1", "DP-2"], "a.png");

        choose_on(&mut state, "DP-2", "b.png");

        assert_eq!(
            send(&mut state),
            [Request::new(Some("DP-2"), &choice("b.png"))]
        );
        assert!(state.previews_draft());
    }

    #[test]
    fn apply_commits_the_draft_and_leaves_nothing_pending() {
        let mut state = previewed("a.png");

        let (sent, requests) = state.begin_apply().unwrap();
        assert!(!state.can_apply());
        assert!(!state.can_cancel());
        assert!(requests[0].theme);
        answer(&mut state, None);
        state.apply_succeeded(sent.clone());

        assert_eq!(state.workflow.applied(), Some(&sent));
        assert_eq!(state.workflow.persisted(), None);
        assert!(!state.can_apply());
        assert!(!state.can_cancel());
        assert_eq!(state.next_preview(), None);
    }

    #[test]
    fn the_theme_is_generated_from_the_last_edited_wallpaper_only() {
        let mut state = previewed_on(&["DP-1", "DP-2"], "a.png");
        choose_on(&mut state, "DP-2", "b.png");
        send(&mut state);
        choose_on(&mut state, "DP-1", "c.png");
        send(&mut state);

        let (_, requests) = state.begin_apply().unwrap();

        let themed: Vec<_> = requests
            .iter()
            .map(|request| (request.monitor.as_deref(), request.theme))
            .collect();
        assert_eq!(themed, [(Some("DP-2"), false), (Some("DP-1"), true)]);
    }

    #[test]
    fn a_retried_apply_sends_only_what_failed() {
        let mut state = previewed_on(&["DP-1", "DP-2"], "a.png");
        choose_on(&mut state, "DP-2", "b.png");
        send(&mut state);
        state.begin_apply().unwrap();
        answer(&mut state, Some("DP-2"));

        let (_, requests) = state.begin_apply().unwrap();

        let monitors: Vec<_> = requests.iter().map(|r| r.monitor.as_deref()).collect();
        assert_eq!(monitors, [Some("DP-2")]);
    }

    #[test]
    fn saving_needs_no_daemon_and_does_not_apply() {
        let mut state = AppState::default();
        choose(&mut state, "a.png");

        let written = state.begin_save().unwrap();
        assert!(!state.can_save());
        state.save_succeeded(written.clone());

        assert_eq!(state.workflow.persisted(), written.settings.as_ref());
        assert_eq!(state.workflow.applied(), None);
        assert_eq!(state.save.count, 1);
        assert!(!state.can_save());
    }

    #[test]
    fn preview_and_apply_leave_the_settings_unsaved() {
        let mut state = previewed("a.png");
        apply(&mut state);

        assert_eq!(state.workflow.persisted(), None);
        assert!(state.can_save());
    }

    #[test]
    fn a_choice_for_one_monitor_can_be_saved() {
        let mut state = AppState::default();
        state.daemon_answered(report_of(&["DP-1", "DP-2"]));

        choose_on(&mut state, "DP-1", "a.png");

        let saving = state.begin_save().unwrap();
        assert_eq!(saving.connected, ["DP-1", "DP-2"]);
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

        state.answered(
            &Request::new(None, &choice("a.png")),
            false,
            Some(problem()),
        );
        state.finish();

        assert_eq!(state.workflow.applied(), None);
        assert!(state.can_apply());
        assert_eq!(state.preview.problem(), Some((Action::Apply, &problem())));
    }

    #[test]
    fn cancel_after_an_apply_restores_the_applied_settings() {
        let mut state = previewed("a.png");
        apply(&mut state);
        choose(&mut state, "b.png");
        send(&mut state);

        let restored = cancel(&mut state);

        assert_eq!(restored, [Request::new(None, &choice("a.png"))]);
        assert_eq!(state.choice(), &choice("a.png"));
        assert_eq!(state.next_preview(), None);
    }

    #[test]
    fn cancel_restores_the_monitor_that_was_changed_after_an_apply() {
        let mut state = previewed_on(&["DP-1", "DP-2"], "a.png");
        choose_on(&mut state, "DP-1", "b.png");
        send(&mut state);
        apply(&mut state);
        choose_on(&mut state, "DP-2", "c.png");
        send(&mut state);

        let restored = cancel(&mut state);

        assert_eq!(restored, [Request::new(Some("DP-2"), &choice("a.png"))]);
        assert_eq!(state.next_preview(), None);
    }

    #[test]
    fn cancel_gives_a_monitor_without_an_apply_its_recorded_wallpaper() {
        let mut state = AppState::default();
        state.daemon_answered(report_of(&["DP-1", "DP-2"]));
        choose_on(&mut state, "DP-1", "a.png");
        send(&mut state);
        apply(&mut state);
        choose_on(&mut state, "DP-2", "b.png");
        send(&mut state);

        let restored = cancel(&mut state);

        assert_eq!(
            restored,
            [Request::new(Some("DP-2"), &choice("second.png"))]
        );
    }

    #[test]
    fn cancel_before_any_apply_restores_each_connected_monitor() {
        let mut state = previewed("a.png");
        choose(&mut state, "b.png");
        send(&mut state);

        let restored = cancel(&mut state);

        assert_eq!(
            restored,
            [Request::new(Some("DP-1"), &choice("before.png"))]
        );
        assert_eq!(state.workflow.draft(), &Settings::default());
        assert!(!state.can_cancel());
    }

    #[test]
    fn a_retried_cancel_restores_only_what_failed() {
        let mut state = previewed_on(&["DP-1", "DP-2"], "a.png");
        state.begin_cancel().unwrap();
        answer(&mut state, Some("DP-2"));
        assert_eq!(state.next_preview(), None);

        let restored = state.begin_cancel().unwrap();

        assert_eq!(
            restored,
            [Request::new(Some("DP-2"), &choice("second.png"))]
        );
    }

    #[test]
    fn a_failed_cancel_keeps_the_draft() {
        let mut state = previewed("a.png");
        state.begin_cancel().unwrap();

        answer(&mut state, Some("DP-1"));

        assert_eq!(state.choice(), &choice("a.png"));
        assert!(state.can_cancel());
        assert_eq!(state.preview.problem(), Some((Action::Cancel, &problem())));
    }

    #[test]
    fn a_draft_edited_during_a_cancel_is_previewed_after_it() {
        let mut state = previewed("a.png");
        let cancelled = state.workflow.draft().clone();
        let requests = state.begin_cancel().unwrap();
        choose(&mut state, "c.png");

        answer(&mut state, None);
        state.cancel_succeeded(&cancelled, &requests);

        assert_eq!(
            state.next_preview(),
            Some(vec![Request::new(None, &choice("c.png"))])
        );
        assert!(state.reads_previous());
    }

    #[test]
    fn a_reconnected_monitor_is_sent_nothing_when_its_choice_did_not_change() {
        let mut state = previewed_on(&["DP-1", "DP-2"], "a.png");
        state.daemon_answered(report_of(&["DP-1"]));

        state.daemon_answered(report_of(&["DP-1", "DP-2"]));

        assert_eq!(state.next_preview(), None);
    }

    #[test]
    fn a_reconnected_monitor_is_sent_the_choice_made_meanwhile() {
        let mut state = previewed_on(&["DP-1", "DP-2"], "a.png");
        state.daemon_answered(report_of(&["DP-1"]));
        choose(&mut state, "b.png");
        send(&mut state);

        state.daemon_answered(report_of(&["DP-1", "DP-2"]));

        assert_eq!(
            state.next_preview(),
            Some(vec![Request::new(Some("DP-2"), &choice("b.png"))])
        );
    }

    #[test]
    fn a_disconnected_monitor_stays_selected_with_its_choice() {
        let mut state = previewed_on(&["DP-1", "DP-2"], "a.png");
        choose_on(&mut state, "DP-2", "b.png");

        state.daemon_answered(report_of(&["DP-1"]));

        assert_eq!(state.target, Target::Monitors(["DP-2".into()].into()));
        assert_eq!(state.choice(), &choice("b.png"));
        assert_eq!(state.next_preview(), None);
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
        state
            .preview
            .begin(Action::Preview, state.next_preview().unwrap());
        answer(&mut state, None);

        assert_eq!(state.cancellation(), Cancellation::Unknown);
        assert!(!state.can_cancel());
    }

    fn swirl(state: &mut AppState) {
        state
            .workflow
            .edit(|draft| draft.transition.name = "swirl".into());
    }

    #[test]
    fn a_new_transition_sends_no_wallpaper() {
        let mut state = previewed("a.png");

        swirl(&mut state);

        assert_eq!(state.next_preview(), None);
        assert!(state.can_apply());
    }

    #[test]
    fn a_new_transition_is_applied_without_a_request_and_is_nothing_to_save() {
        let mut state = previewed("a.png");
        apply(&mut state);
        let written = state.begin_save().unwrap();
        state.save_succeeded(written);

        swirl(&mut state);

        assert!(!state.can_save());
        assert!(apply(&mut state).is_empty());
        assert_eq!(state.workflow.applied().unwrap().transition.name, "swirl");
    }

    #[test]
    fn playing_the_transition_blanks_the_monitor_first() {
        let mut state = previewed("a.png");
        swirl(&mut state);

        let requests = state.begin_replay().unwrap();

        assert_eq!(requests.len(), 1);
        assert!(requests[0].blank);
        assert_eq!(requests[0].transition.name, "swirl");
        assert!(!state.can_replay());
    }

    #[test]
    fn a_paused_daemon_is_not_asked_to_play_a_transition() {
        let mut state = previewed("a.png");

        state.daemon_answered(Report {
            playback: Playback::Paused,
            ..report()
        });

        assert!(!state.can_replay());
    }

    #[test]
    fn image_effects_are_saved_and_cancelled_without_a_wallpaper() {
        let mut state = AppState::default();
        state.effects.load(Values::default());
        state.effects.set(ImageEffect::Blur, 4.0);
        assert!(!state.can_apply());

        let saving = state.begin_save().unwrap();

        assert_eq!(saving.settings, None);
        assert_eq!(saving.effects, [(ImageEffect::Blur, 4.0)]);
        assert!(state.can_cancel());
        assert_eq!(state.begin_cancel(), None);
        assert!(!state.effects.has_changes());
    }

    #[test]
    fn an_outage_keeps_when_it_started_and_is_remembered_after_it() {
        let mut state = AppState::default();
        state.daemon_lost("no socket".into(), String::new());
        let started = state.last_failure.clone().unwrap();

        std::thread::sleep(std::time::Duration::from_millis(5));
        state.daemon_lost("no socket".into(), String::new());

        assert_eq!(state.last_failure.as_ref(), Some(&started));
        state.daemon_answered(Report {
            playback: Playback::Running,
            warning: None,
            version: None,
            monitors: None,
        });
        let remembered = state.last_failure.clone().unwrap();
        assert!(!remembered.ongoing);
        assert_eq!(remembered.reason, "no socket");

        state.daemon_lost("no socket".into(), String::new());

        assert!(state.last_failure.unwrap().since > started.since);
    }

    #[test]
    fn without_preview_on_select_nothing_is_sent_until_apply() {
        let mut state = AppState {
            connection: Connection::Reachable,
            ..AppState::default()
        };
        state.preferences.preview_on_select = false;
        state.edit(|choice| choice.wallpaper = Some("/walls/a.png".into()));

        assert_eq!(state.next_preview(), None);
        assert!(state.can_cancel());
        let (_, requests) = state.begin_apply().unwrap();
        assert_eq!(requests.len(), 1);
    }
}
