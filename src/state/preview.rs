//! What has been sent to the monitors, and what to send next.

use std::path::PathBuf;

use super::library::Problem;
use super::settings::Settings;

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
    /// The last settings sent, whether wallr accepted them or not: each attempt
    /// runs the user's hooks, so a rejected one is not repeated on its own.
    attempted: Option<Settings>,
    problem: Option<(Action, Problem)>,
    /// What the monitors displayed before the first preview since the last
    /// apply or cancel. `None` until read.
    previous: Option<Displayed>,
    /// Whether the monitors may differ from what they displayed then.
    changed: bool,
}

impl Preview {
    /// The settings to send now, if any.
    ///
    /// One request at a time, so that a slow one cannot land after a newer one.
    pub(super) fn next<'a>(&self, draft: &'a Settings) -> Option<&'a Settings> {
        let wanted = self.running.is_none()
            && draft.wallpaper.is_some()
            && self.attempted.as_ref() != Some(draft);
        wanted.then_some(draft)
    }

    pub(crate) fn begin(&mut self, settings: Settings) {
        self.running = Some(Action::Preview);
        self.problem = None;
        self.attempted = Some(settings);
    }

    /// Apply sends the draft, which must then not be previewed again.
    pub(super) fn begin_apply(&mut self, settings: Settings) {
        self.begin(settings);
        self.running = Some(Action::Apply);
    }

    pub(super) fn begin_cancel(&mut self) {
        self.running = Some(Action::Cancel);
        self.problem = None;
    }

    pub(crate) fn succeeded(&mut self) {
        self.running = None;
    }

    pub(crate) fn failed(&mut self, problem: Problem) {
        let action = self.running.take().unwrap_or(Action::Preview);
        self.problem = Some((action, problem));
    }

    /// Nothing reached wallr. A preview is simply still to be sent, but the user
    /// must be told that the apply or cancel they asked for did not happen.
    pub(crate) fn not_sent(&mut self, problem: Problem) {
        if self.running == Some(Action::Preview) {
            self.running = None;
            self.attempted = None;
        } else {
            self.failed(problem);
        }
    }

    /// Send the preview again, at the user's request.
    pub(crate) fn retry(&mut self) {
        self.problem = None;
        self.attempted = None;
    }

    /// Start over from what the monitors now display: `shown`, after an apply or
    /// a cancel.
    pub(super) fn settle(&mut self, shown: Option<Settings>) {
        *self = Self {
            attempted: shown,
            ..Self::default()
        };
    }

    /// A request changed, or may have changed, what the monitors display.
    pub(crate) fn mark_changed(&mut self) {
        self.changed = true;
    }

    pub(crate) fn has_changed_monitors(&self) -> bool {
        self.changed
    }

    /// Whether what the monitors display still has to be read. Once a preview
    /// has changed them, reading again would name a previewed wallpaper.
    pub(super) fn needs_previous(&self) -> bool {
        !self.changed || self.previous.is_none()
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

    /// Whether wallr accepted exactly these settings last.
    pub(crate) fn shows(&self, settings: &Settings) -> bool {
        self.running.is_none()
            && self.problem.is_none()
            && self.attempted.as_ref() == Some(settings)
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

    fn wallpaper(name: &str) -> Settings {
        Settings {
            wallpaper: Some(PathBuf::from(name)),
            ..Settings::default()
        }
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

        assert_eq!(preview.next(&Settings::default()), None);
    }

    #[test]
    fn edits_made_during_a_request_are_sent_after_it() {
        let mut preview = Preview::default();
        preview.begin(wallpaper("first.png"));
        assert_eq!(preview.next(&wallpaper("last.png")), None);

        preview.succeeded();

        let last = wallpaper("last.png");
        assert_eq!(preview.next(&last), Some(&last));
    }

    #[test]
    fn a_rejected_preview_is_not_repeated_until_retried() {
        let mut preview = Preview::default();
        let draft = wallpaper("a.png");
        preview.begin(draft.clone());
        preview.failed(problem());
        assert_eq!(preview.next(&draft), None);
        assert!(!preview.shows(&draft));

        preview.retry();

        assert_eq!(preview.next(&draft), Some(&draft));
        assert_eq!(preview.problem(), None);
    }

    #[test]
    fn a_preview_that_never_reached_wallr_is_still_to_be_sent() {
        let mut preview = Preview::default();
        let draft = wallpaper("a.png");
        preview.begin(draft.clone());

        preview.not_sent(problem());

        assert_eq!(preview.next(&draft), Some(&draft));
        assert_eq!(preview.problem(), None);
    }

    #[test]
    fn an_apply_that_never_reached_wallr_is_reported() {
        let mut preview = Preview::default();
        preview.begin_apply(wallpaper("a.png"));

        preview.not_sent(problem());

        assert_eq!(preview.problem(), Some((Action::Apply, &problem())));
        assert_eq!(preview.next(&wallpaper("a.png")), None);
    }

    #[test]
    fn the_previous_wallpapers_are_read_until_the_monitors_change() {
        let mut preview = Preview::default();
        assert!(preview.needs_previous());
        preview.remember_previous(Vec::new());
        assert!(preview.needs_previous());

        preview.mark_changed();

        assert!(!preview.needs_previous());
    }
}
