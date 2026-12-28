//! The preview, apply, save and cancel rules.
//!
//! Three values are kept apart because they diverge: the draft is what the
//! controls show, the applied settings are what cancel returns to, and the
//! persisted settings are what survives a restart.
//!
//! Previewing changes nothing here. wallr does record a preview as the current
//! wallpaper, so the applied settings must be read before the first preview and
//! sent again to undo it. See `docs/wallr-gaps.md`.

use super::settings::{Choice, Settings};

/// The settings at each stage.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Workflow {
    draft: Settings,
    /// `None` while unknown, for instance when wallr is not running.
    applied: Option<Settings>,
    /// `None` until the configuration has been read or written.
    persisted: Option<Settings>,
}

impl Workflow {
    pub(crate) fn draft(&self) -> &Settings {
        &self.draft
    }

    pub(crate) fn applied(&self) -> Option<&Settings> {
        self.applied.as_ref()
    }

    #[cfg(test)]
    pub(crate) fn persisted(&self) -> Option<&Settings> {
        self.persisted.as_ref()
    }

    pub(crate) fn edit(&mut self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.draft);
    }

    /// Reset the controls after a cancel, to the applied settings, else nothing
    /// chosen. Not to the saved ones, which the monitors may not display.
    ///
    /// Returns whether the controls were reset. `cancelled` is the draft when the user cancelled: an edit made while wallr
    /// was restoring is newer than the cancel, and is kept.
    pub(crate) fn discard_draft(&mut self, cancelled: &Settings) -> bool {
        if self.draft != *cancelled {
            return false;
        }
        self.draft = self.applied.clone().unwrap_or_default();
        true
    }

    /// Record that wallr accepted `sent`.
    ///
    /// Takes the settings that were sent, not the draft: the user may have kept
    /// editing while the request was in flight. There is no failure
    /// counterpart, because a failed request must leave everything untouched.
    pub(crate) fn confirm_applied(&mut self, sent: Settings) {
        self.applied = Some(sent);
    }

    /// Record that wallr accepted one request of an apply, so that a partial
    /// failure sends only the rest again.
    pub(crate) fn confirm_applied_on(&mut self, monitor: Option<&str>, choice: Choice) {
        self.applied.get_or_insert_default().record(monitor, choice);
    }

    /// Record that `written` reached the configuration file.
    pub(crate) fn confirm_saved(&mut self, written: Settings) {
        self.persisted = Some(written);
    }

    pub(crate) fn has_unapplied_changes(&self) -> bool {
        differs(&self.draft, self.applied.as_ref())
    }

    /// Ignores the transition, which wallr's file cannot hold.
    pub(crate) fn has_unsaved_changes(&self) -> bool {
        let saved = self.persisted.clone().unwrap_or_default();
        self.draft.all != saved.all || self.draft.monitors != saved.monitors
    }
}

/// With no baseline, an untouched draft is not a change: a fresh window must
/// not claim that something is pending.
fn differs(draft: &Settings, baseline: Option<&Settings>) -> bool {
    match baseline {
        Some(baseline) => draft != baseline,
        None => *draft != Settings::default(),
    }
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;

    use pretty_assertions::assert_eq;

    use super::super::settings::ScalingMode;
    use super::*;

    fn wallpaper(name: &str) -> Settings {
        Settings {
            all: Choice {
                wallpaper: Some(PathBuf::from(name)),
                ..Choice::default()
            },
            ..Settings::default()
        }
    }

    fn choose(workflow: &mut Workflow, name: &str) {
        workflow.edit(|draft| draft.all.wallpaper = Some(PathBuf::from(name)));
    }

    #[test]
    fn a_new_workflow_has_nothing_pending() {
        let workflow = Workflow::default();

        assert!(!workflow.has_unapplied_changes());
        assert!(!workflow.has_unsaved_changes());
    }

    #[test]
    fn an_edit_is_neither_applied_nor_saved() {
        let mut workflow = Workflow::default();

        workflow.edit(|draft| draft.all.scaling = ScalingMode::Fit);

        assert_eq!(workflow.applied(), None);
        assert_eq!(workflow.persisted(), None);
        assert!(workflow.has_unapplied_changes());
        assert!(workflow.has_unsaved_changes());
    }

    #[test]
    fn discarding_the_draft_restores_the_applied_settings() {
        let mut workflow = Workflow::default();
        workflow.confirm_applied(wallpaper("applied.png"));
        choose(&mut workflow, "draft.png");

        workflow.discard_draft(&wallpaper("draft.png"));

        assert_eq!(workflow.draft(), &wallpaper("applied.png"));
        assert!(!workflow.has_unapplied_changes());
    }

    #[test]
    fn discarding_the_draft_without_an_apply_leaves_nothing_chosen() {
        let mut workflow = Workflow::default();
        workflow.confirm_saved(wallpaper("saved.png"));
        choose(&mut workflow, "draft.png");

        workflow.discard_draft(&wallpaper("draft.png"));

        assert_eq!(workflow.draft(), &Settings::default());
    }

    #[test]
    fn an_edit_made_during_a_cancel_is_kept() {
        let mut workflow = Workflow::default();
        choose(&mut workflow, "later.png");

        workflow.discard_draft(&wallpaper("cancelled.png"));

        assert_eq!(workflow.draft(), &wallpaper("later.png"));
    }

    #[test]
    fn apply_does_not_save() {
        let mut workflow = Workflow::default();
        workflow.confirm_saved(wallpaper("saved.png"));
        choose(&mut workflow, "new.png");

        workflow.confirm_applied(workflow.draft().clone());

        assert_eq!(workflow.persisted(), Some(&wallpaper("saved.png")));
        assert!(!workflow.has_unapplied_changes());
        assert!(workflow.has_unsaved_changes());
    }

    #[test]
    fn save_does_not_mark_the_settings_as_applied() {
        let mut workflow = Workflow::default();
        choose(&mut workflow, "new.png");

        workflow.confirm_saved(workflow.draft().clone());

        assert!(workflow.has_unapplied_changes());
        assert!(!workflow.has_unsaved_changes());
    }

    #[test]
    fn an_edit_made_during_an_apply_stays_pending() {
        let mut workflow = Workflow::default();
        choose(&mut workflow, "sent.png");
        let sent = workflow.draft().clone();
        choose(&mut workflow, "later.png");

        workflow.confirm_applied(sent);

        assert_eq!(workflow.draft(), &wallpaper("later.png"));
        assert!(workflow.has_unapplied_changes());
    }
}
