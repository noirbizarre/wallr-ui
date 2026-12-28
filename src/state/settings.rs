//! The wallpaper settings that move through the workflow.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::library::Format;
use super::transition::Transition;
use crate::i18n::noop;

/// What one monitor, or every monitor, should display.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Choice {
    pub(crate) wallpaper: Option<PathBuf>,
    pub(crate) scaling: ScalingMode,
    /// The frame rate limit of a video. `None` leaves wallr's own setting.
    pub(crate) fps: Option<u32>,
}

impl Choice {
    /// The frame rate limit, when the wallpaper is a video. wallr keeps a limit
    /// beyond the wallpaper it was sent with, so an image must not carry the one
    /// chosen for a video.
    pub(crate) fn video_fps(&self) -> Option<u32> {
        let video = self.wallpaper.as_deref().and_then(Format::of);
        self.fps.filter(|_| video.is_some_and(Format::is_video))
    }
}

/// One complete choice of what wallr should display.
///
/// A whole value rather than a list of changes: wallr has no rollback command,
/// so restoring means sending everything again.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct Settings {
    /// For every monitor that has no choice of its own.
    pub(crate) all: Choice,
    /// The monitors that differ, by connector name. Monitors that are not
    /// connected stay here, so that their choice survives a reconnection.
    pub(crate) monitors: BTreeMap<String, Choice>,
    /// Played on every monitor. It changes nothing by itself, so it is not
    /// part of a [`Choice`]: editing it must not send the wallpapers again.
    pub(crate) transition: Transition,
}

impl Settings {
    /// What the monitor `name` should display.
    pub(crate) fn on(&self, name: &str) -> &Choice {
        self.monitors.get(name).unwrap_or(&self.all)
    }

    /// Change the choice of the targeted monitors.
    pub(crate) fn edit(&mut self, target: &Target, change: impl Fn(&mut Choice)) {
        match target {
            // Changes only what was edited, so that a monitor keeps its own
            // wallpaper when the user changes the scaling mode of all of them.
            Target::AllMonitors => {
                change(&mut self.all);
                self.monitors.values_mut().for_each(change);
            }
            Target::Monitors(names) => {
                for name in names {
                    let mut choice = self.on(name).clone();
                    change(&mut choice);
                    self.monitors.insert(name.clone(), choice);
                }
            }
        }
        self.normalize();
    }

    /// Record the choice of one monitor, or of every monitor when `monitor` is
    /// `None`.
    pub(crate) fn record(&mut self, monitor: Option<&str>, choice: Choice) {
        match monitor {
            Some(name) => {
                self.monitors.insert(name.to_owned(), choice);
            }
            None => {
                self.all = choice;
                self.monitors.clear();
            }
        }
        self.normalize();
    }

    pub(crate) fn has_wallpaper(&self) -> bool {
        self.all.wallpaper.is_some() || self.monitors.values().any(|c| c.wallpaper.is_some())
    }

    /// Whether a monitor has a scaling mode or a video frame rate limit of its
    /// own, which wallr's configuration file cannot hold.
    pub(crate) fn has_unsavable_difference(&self) -> bool {
        self.monitors.values().any(|choice| {
            choice.scaling != self.all.scaling
                || choice
                    .video_fps()
                    .is_some_and(|fps| Some(fps) != self.all.video_fps())
        })
    }

    /// A monitor with the same choice as all monitors is not listed, so that
    /// two settings that display the same compare equal.
    fn normalize(&mut self) {
        let all = &self.all;
        self.monitors.retain(|_, choice| choice != all);
    }
}

/// The outputs a wallpaper is meant for.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) enum Target {
    #[default]
    AllMonitors,
    Monitors(BTreeSet<String>),
}

impl Target {
    pub(crate) fn contains(&self, monitor: &str) -> bool {
        match self {
            Self::AllMonitors => true,
            Self::Monitors(names) => names.contains(monitor),
        }
    }
}

/// How the image is mapped onto an output, matching wallr's scaling modes.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum ScalingMode {
    #[default]
    Fill,
    Fit,
    Stretch,
    Center,
    Tile,
}

impl ScalingMode {
    /// In the order the controls list them.
    pub(crate) const ALL: [Self; 5] = [
        Self::Fill,
        Self::Fit,
        Self::Stretch,
        Self::Center,
        Self::Tile,
    ];

    /// wallr's name for the mode, on its socket and in its configuration.
    pub(crate) fn wallr_name(self) -> &'static str {
        match self {
            Self::Fill => "fill",
            Self::Fit => "fit",
            Self::Stretch => "stretch",
            Self::Center => "center",
            Self::Tile => "tile",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Fill => noop("Fill"),
            Self::Fit => noop("Fit"),
            Self::Stretch => noop("Stretch"),
            Self::Center => noop("Center"),
            Self::Tile => noop("Tile"),
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    fn only(name: &str) -> Target {
        Target::Monitors([name.to_owned()].into())
    }

    fn wallpaper(name: &'static str) -> impl Fn(&mut Choice) {
        move |choice| choice.wallpaper = Some(name.into())
    }

    #[test]
    fn a_choice_for_one_monitor_leaves_the_others() {
        let mut settings = Settings::default();
        settings.edit(&Target::AllMonitors, wallpaper("a.png"));

        settings.edit(&only("DP-2"), wallpaper("b.png"));

        assert_eq!(settings.on("DP-1").wallpaper, Some("a.png".into()));
        assert_eq!(settings.on("DP-2").wallpaper, Some("b.png".into()));
    }

    #[test]
    fn a_wallpaper_for_all_monitors_replaces_those_of_each_monitor() {
        let mut settings = Settings::default();
        settings.edit(&only("DP-2"), wallpaper("b.png"));

        settings.edit(&Target::AllMonitors, wallpaper("a.png"));

        assert!(settings.monitors.is_empty());
    }

    #[test]
    fn a_scaling_mode_for_all_monitors_keeps_their_wallpapers() {
        let mut settings = Settings::default();
        settings.edit(&only("DP-2"), wallpaper("b.png"));

        settings.edit(&Target::AllMonitors, |choice| {
            choice.scaling = ScalingMode::Fit;
        });

        assert_eq!(settings.on("DP-2").wallpaper, Some("b.png".into()));
        assert_eq!(settings.on("DP-2").scaling, ScalingMode::Fit);
    }

    #[test]
    fn a_scaling_mode_of_one_monitor_cannot_be_saved() {
        let mut settings = Settings::default();
        settings.edit(&only("DP-2"), wallpaper("b.png"));
        assert!(!settings.has_unsavable_difference());

        settings.edit(&only("DP-2"), |choice| choice.scaling = ScalingMode::Fit);

        assert!(settings.has_unsavable_difference());
    }

    #[test]
    fn the_scaling_modes_are_listed_as_wallr_names_them() {
        assert_eq!(
            ScalingMode::ALL.map(ScalingMode::label),
            ["Fill", "Fit", "Stretch", "Center", "Tile"]
        );
        // The values wallr accepts in its configuration and on its socket.
        assert_eq!(
            ScalingMode::ALL.map(ScalingMode::wallr_name),
            ["fill", "fit", "stretch", "center", "tile"]
        );
    }
}
