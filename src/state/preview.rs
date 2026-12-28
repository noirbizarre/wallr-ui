//! What has been sent to the monitors, and how each request went.

use std::collections::BTreeSet;
use std::path::PathBuf;

use super::daemon::Monitor;
use super::library::Problem;
use super::plan::{self, Request};
use super::settings::{Choice, Settings};

/// The wallpaper of each monitor, by monitor name.
pub(crate) type Displayed = Vec<(String, PathBuf)>;

/// What a request to wallr is for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Action {
    Preview,
    Apply,
    Cancel,
}

/// The requests that change what the monitors display.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Preview {
    running: Option<Action>,
    /// The requests in flight, in the order wallr answers them.
    requests: Vec<Request>,
    /// What each monitor was last sent, whether wallr accepted it or not: each
    /// attempt runs the user's hooks, so a rejected one is not repeated on its
    /// own.
    attempted: Settings,
    /// The disconnected monitors, whose entry in `attempted` a request for every
    /// monitor must leave alone.
    absent: BTreeSet<String>,
    /// The targets of the requests that failed. `None` is every monitor.
    failed: BTreeSet<Option<String>>,
    problem: Option<(Action, Problem)>,
    /// What the monitors displayed before the first preview since the last
    /// apply or cancel. `None` until read.
    previous: Option<Displayed>,
    /// The targets that may differ from what they displayed then.
    touched: BTreeSet<Option<String>>,
}

impl Preview {
    /// The requests a preview of `draft` needs now.
    ///
    /// One batch at a time, so that a slow one cannot land after a newer one.
    pub(super) fn next(&self, draft: &Settings, connected: &[Monitor]) -> Vec<Request> {
        if self.running.is_some() {
            return Vec::new();
        }
        plan::changes(draft, &[&self.attempted], connected)
    }

    pub(super) fn attempted(&self) -> &Settings {
        &self.attempted
    }

    pub(crate) fn begin(&mut self, action: Action, requests: Vec<Request>) {
        self.running = Some(action);
        for request in &requests {
            // A cancel is recorded once it succeeds: recording it now would
            // preview the draft again if it fails.
            if action != Action::Cancel {
                self.record(request.monitor.as_deref(), request.choice.clone());
            }
            match &request.monitor {
                Some(_) => {
                    self.failed.remove(&request.monitor);
                }
                None => self.failed.clear(),
            }
        }
        if self.failed.is_empty() {
            self.problem = None;
        }
        self.requests = requests;
    }

    pub(crate) fn requests(&self) -> &[Request] {
        &self.requests
    }

    /// Record how one request went. `changed` says whether the monitors
    /// changed, or may have.
    pub(super) fn answered(
        &mut self,
        monitor: Option<&str>,
        changed: bool,
        problem: Option<Problem>,
    ) {
        let target = monitor.map(str::to_owned);
        if changed {
            self.touched.insert(target.clone());
        }
        if let (Some(problem), Some(action)) = (problem, self.running) {
            self.failed.insert(target);
            self.problem = Some((action, problem));
        }
    }

    /// Every request in flight has been answered.
    pub(super) fn finish(&mut self) {
        // What a partial cancel restored needs no second restore.
        if self.running == Some(Action::Cancel) && !self.failed.is_empty() {
            self.touched.clone_from(&self.failed);
        }
        self.running = None;
        self.requests.clear();
    }

    /// The worker panicked, so how far it got is not known.
    pub(crate) fn crashed(&mut self, problem: Problem) {
        for request in std::mem::take(&mut self.requests) {
            self.answered(request.monitor.as_deref(), true, Some(problem.clone()));
        }
        self.running = None;
    }

    /// Nothing of this request reached wallr. A preview is simply still to be
    /// sent, but the user must be told that the apply or cancel they asked for
    /// did not happen.
    pub(super) fn not_sent(&mut self, monitor: Option<&str>, problem: Problem) {
        if self.running == Some(Action::Preview) {
            self.record(monitor, Choice::default());
        } else {
            self.answered(monitor, false, Some(problem));
        }
    }

    /// Send what failed again, at the user's request.
    pub(crate) fn retry(&mut self) {
        self.problem = None;
        for target in std::mem::take(&mut self.failed) {
            self.record(target.as_deref(), Choice::default());
        }
    }

    /// Start over after an apply or a cancel, keeping what was sent.
    pub(super) fn settle(&mut self) {
        *self = Self {
            attempted: std::mem::take(&mut self.attempted),
            absent: std::mem::take(&mut self.absent),
            ..Self::default()
        };
    }

    /// Start over with monitors that display `shown`, without any request.
    pub(super) fn settle_on(&mut self, shown: &Settings) {
        self.settle();
        let mut attempted = shown.clone();
        for name in &self.absent {
            attempted
                .monitors
                .insert(name.clone(), self.attempted.on(name).clone());
        }
        self.attempted = attempted;
    }

    /// Record what the monitors display after a cancel.
    pub(super) fn restored(&mut self, requests: &[Request]) {
        for request in requests {
            self.record(request.monitor.as_deref(), request.choice.clone());
        }
    }

    /// The monitor `name` was disconnected: remember what it was sent, so that
    /// only a change made meanwhile is sent when it comes back.
    pub(super) fn disconnected(&mut self, name: &str) {
        let sent = self.attempted.on(name).clone();
        self.attempted.monitors.insert(name.to_owned(), sent);
        self.absent.insert(name.to_owned());
    }

    pub(super) fn connected(&mut self, name: &str) {
        self.absent.remove(name);
    }

    fn record(&mut self, monitor: Option<&str>, choice: Choice) {
        if let Some(name) = monitor {
            self.attempted.monitors.insert(name.to_owned(), choice);
        } else {
            self.attempted.all = choice;
            let absent = &self.absent;
            self.attempted
                .monitors
                .retain(|name, _| absent.contains(name));
        }
    }

    pub(super) fn touched(&self) -> &BTreeSet<Option<String>> {
        &self.touched
    }

    /// Whether what the monitors display still has to be read. Once a preview
    /// has changed them, reading again would name a previewed wallpaper.
    pub(super) fn needs_previous(&self) -> bool {
        self.touched.is_empty() || self.previous.is_none()
    }

    pub(crate) fn remember_previous(&mut self, displayed: Displayed) {
        self.previous = Some(displayed);
    }

    pub(crate) fn previous(&self) -> Option<&Displayed> {
        self.previous.as_ref()
    }

    pub(crate) fn running(&self) -> Option<Action> {
        self.running
    }

    /// The last request that failed, and why.
    pub(crate) fn problem(&self) -> Option<(Action, &Problem)> {
        self.problem
            .as_ref()
            .map(|(action, problem)| (*action, problem))
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn choice(name: &str) -> Choice {
        Choice {
            wallpaper: Some(PathBuf::from(name)),
            ..Choice::default()
        }
    }

    fn wallpaper(name: &str) -> Settings {
        Settings {
            all: choice(name),
            ..Settings::default()
        }
    }

    fn send(preview: &mut Preview, name: &str) {
        preview.begin(Action::Preview, preview.next(&wallpaper(name), &[]));
    }

    fn problem() -> Problem {
        Problem {
            reason: "daemon is paused".into(),
            help: "resume it".into(),
        }
    }

    #[test]
    fn nothing_is_sent_until_a_wallpaper_is_chosen() {
        let preview = Preview::default();

        assert_eq!(preview.next(&Settings::default(), &[]), []);
    }

    #[test]
    fn edits_made_during_a_request_are_sent_after_it() {
        let mut preview = Preview::default();
        send(&mut preview, "first.png");
        assert_eq!(preview.next(&wallpaper("last.png"), &[]), []);

        preview.finish();

        assert_eq!(
            preview.next(&wallpaper("last.png"), &[]),
            [Request::new(None, &choice("last.png"))]
        );
    }

    #[test]
    fn a_rejected_preview_is_not_repeated_until_retried() {
        let mut preview = Preview::default();
        send(&mut preview, "a.png");
        preview.answered(None, false, Some(problem()));
        preview.finish();
        assert_eq!(preview.next(&wallpaper("a.png"), &[]), []);

        preview.retry();

        assert_eq!(preview.next(&wallpaper("a.png"), &[]).len(), 1);
        assert_eq!(preview.problem(), None);
    }

    #[test]
    fn a_retry_sends_only_what_failed() {
        let mut preview = Preview::default();
        let requests = vec![
            Request::new(Some("DP-1"), &choice("a.png")),
            Request::new(Some("DP-2"), &choice("b.png")),
        ];
        let draft = Settings {
            monitors: [
                ("DP-1".to_owned(), choice("a.png")),
                ("DP-2".to_owned(), choice("b.png")),
            ]
            .into(),
            ..Settings::default()
        };
        preview.begin(Action::Preview, requests.clone());
        preview.answered(Some("DP-1"), true, None);
        preview.answered(Some("DP-2"), false, Some(problem()));
        preview.finish();

        preview.retry();

        assert_eq!(preview.next(&draft, &[]), requests[1..]);
    }

    #[test]
    fn a_preview_that_never_reached_wallr_is_still_to_be_sent() {
        let mut preview = Preview::default();
        send(&mut preview, "a.png");

        preview.not_sent(None, problem());
        preview.finish();

        assert_eq!(preview.next(&wallpaper("a.png"), &[]).len(), 1);
        assert_eq!(preview.problem(), None);
    }

    #[test]
    fn an_apply_that_never_reached_wallr_is_reported() {
        let mut preview = Preview::default();
        preview.begin(Action::Apply, vec![Request::new(None, &choice("a.png"))]);

        preview.not_sent(None, problem());
        preview.finish();

        assert_eq!(preview.problem(), Some((Action::Apply, &problem())));
        assert_eq!(preview.next(&wallpaper("a.png"), &[]), []);
    }

    #[test]
    fn the_previous_wallpapers_are_read_until_the_monitors_change() {
        let mut preview = Preview::default();
        assert!(preview.needs_previous());
        preview.remember_previous(Vec::new());
        assert!(preview.needs_previous());

        preview.answered(None, true, None);

        assert!(!preview.needs_previous());
    }
}
