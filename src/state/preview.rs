//! What is being previewed on the monitors, and what to send next.

use std::path::PathBuf;

use super::library::Problem;
use super::settings::Settings;

/// The wallpaper of each monitor, by monitor name.
pub(crate) type Displayed = Vec<(String, PathBuf)>;

/// The previews sent to wallr.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Preview {
    sending: bool,
    /// The last settings sent, whether wallr accepted them or not: each attempt
    /// runs the user's hooks, so a rejected one is not repeated on its own.
    attempted: Option<Settings>,
    problem: Option<Problem>,
    /// `None` until read. Cancel (issue #7) has to send these again.
    previous: Option<Displayed>,
}

impl Preview {
    /// The settings to send now, if any.
    ///
    /// One request at a time, so that a slow one cannot land after a newer one.
    pub(super) fn next<'a>(&self, draft: &'a Settings) -> Option<&'a Settings> {
        let wanted =
            !self.sending && draft.wallpaper.is_some() && self.attempted.as_ref() != Some(draft);
        wanted.then_some(draft)
    }

    pub(crate) fn begin(&mut self, settings: Settings) {
        self.sending = true;
        self.problem = None;
        self.attempted = Some(settings);
    }

    pub(crate) fn succeeded(&mut self) {
        self.sending = false;
    }

    pub(crate) fn failed(&mut self, problem: Problem) {
        self.sending = false;
        self.problem = Some(problem);
    }

    /// Nothing reached wallr, so the same settings are still to be sent.
    pub(crate) fn not_sent(&mut self) {
        self.sending = false;
        self.attempted = None;
    }

    /// Send again, at the user's request.
    pub(crate) fn retry(&mut self) {
        self.problem = None;
        self.attempted = None;
    }

    /// Keep only the first answer: a later one would name a previewed
    /// wallpaper.
    pub(crate) fn remember_previous(&mut self, displayed: Displayed) {
        self.previous.get_or_insert(displayed);
    }

    pub(crate) fn previous(&self) -> Option<&Displayed> {
        self.previous.as_ref()
    }

    pub(crate) fn is_sending(&self) -> bool {
        self.sending
    }

    /// Whether wallr accepted exactly these settings last.
    pub(crate) fn shows(&self, settings: &Settings) -> bool {
        !self.sending && self.problem.is_none() && self.attempted.as_ref() == Some(settings)
    }

    pub(crate) fn problem(&self) -> Option<&Problem> {
        self.problem.as_ref()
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

        preview.not_sent();

        assert_eq!(preview.next(&draft), Some(&draft));
    }

    #[test]
    fn the_wallpapers_displayed_before_the_first_preview_are_kept() {
        let mut preview = Preview::default();
        let before = vec![("DP-1".to_owned(), PathBuf::from("before.png"))];
        preview.remember_previous(before.clone());

        preview.remember_previous(vec![("DP-1".to_owned(), PathBuf::from("tried.png"))]);

        assert_eq!(preview.previous(), Some(&before));
    }
}
