//! The animation wallr plays when it changes a wallpaper.
//!
//! wallr neither lists its transitions on the socket nor saves one in its
//! configuration file, so what it offers is written down here. See
//! `docs/wallr-gaps.md`.

use crate::i18n::noop;
use std::collections::BTreeMap;

/// wallr's built-in transitions, by wire name and label. All of them exist since
/// wallr 0.9.0, the oldest release wallr-ui accepts.
pub(crate) const BUILT_IN: [(&str, &str); 19] = [
    ("fade", noop("Fade")),
    ("wipe", noop("Wipe")),
    ("slide", noop("Slide")),
    ("wave", noop("Wave")),
    ("grow", noop("Grow")),
    ("outer", noop("Outer")),
    ("liquid_glass", noop("Liquid glass")),
    ("cross_zoom", noop("Cross zoom")),
    ("rgb_glitch", noop("RGB glitch")),
    ("liquid_warp", noop("Liquid warp")),
    ("light_sweep", noop("Light sweep")),
    ("mosaic_dissolve", noop("Mosaic dissolve")),
    ("ripple_wipe", noop("Ripple wipe")),
    ("doorway", noop("Doorway")),
    ("swirl", noop("Swirl")),
    ("pixelize", noop("Pixelize")),
    ("tracing", noop("Tracing")),
    ("character_trace", noop("Character trace")),
    ("colony", noop("Colony")),
];

/// wallr's own bound on `duration_ms`.
pub(crate) const MAX_DURATION_MS: u32 = 60_000;
/// wallr fades images over 2 s by default, too slow to compare settings.
const DEFAULT_DURATION_MS: u32 = 300;

/// The transition, the same for every monitor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Transition {
    /// A name of [`BUILT_IN`], or the file name of a custom shader.
    pub(crate) name: String,
    pub(crate) duration_ms: u32,
    pub(crate) easing: Easing,
    pub(crate) direction: Direction,
    /// Only what differs from wallr's defaults, in thousandths, which keeps the
    /// settings comparable.
    values: BTreeMap<Parameter, u32>,
}

impl Default for Transition {
    fn default() -> Self {
        Self {
            name: "fade".into(),
            duration_ms: DEFAULT_DURATION_MS,
            easing: Easing::default(),
            direction: Direction::default(),
            values: BTreeMap::new(),
        }
    }
}

impl Transition {
    pub(crate) fn is_custom(&self) -> bool {
        !BUILT_IN.iter().any(|&(name, _)| name == self.name)
    }

    /// Whether wallr plays this without being told about it.
    pub(crate) fn is_wallr_default(&self) -> bool {
        self.name == "fade" && self.easing == Easing::default()
    }

    /// A custom shader takes no settings but the duration.
    pub(crate) fn has_easing(&self) -> bool {
        !self.is_custom()
    }

    pub(crate) fn has_direction(&self) -> bool {
        matches!(self.name.as_str(), "wipe" | "slide")
    }

    /// The numeric settings this transition uses.
    pub(crate) fn parameters(&self) -> &'static [Parameter] {
        use Parameter::{Amplitude, Angle, Frequency, Intensity, OriginX, OriginY, Softness};
        match self.name.as_str() {
            "fade" | "slide" => &[],
            "wipe" => &[Angle, Softness],
            "wave" => &[Angle, OriginX, OriginY, Frequency, Amplitude],
            "grow" | "outer" => &[OriginX, OriginY],
            _ if self.is_custom() => &[],
            _ => &[Intensity],
        }
    }

    /// `None` when wallr's default applies.
    pub(crate) fn value(&self, parameter: Parameter) -> Option<f64> {
        self.values
            .get(&parameter)
            .map(|&value| f64::from(value) / 1000.0)
    }

    /// `None`, or wallr's default, leaves the setting to wallr.
    pub(crate) fn set(&mut self, parameter: Parameter, value: Option<f64>) {
        let (min, max) = parameter.range();
        let thousandths = |value: f64| (value.clamp(min, max) * 1000.0).round() as u32;
        let default = parameter.default().map(thousandths);
        match value.map(thousandths).filter(|&v| Some(v) != default) {
            Some(value) => self.values.insert(parameter, value),
            None => self.values.remove(&parameter),
        };
    }
}

/// A numeric setting of some transitions.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Parameter {
    Angle,
    OriginX,
    OriginY,
    Softness,
    Frequency,
    Amplitude,
    Intensity,
}

impl Parameter {
    pub(crate) const ALL: [Self; 7] = [
        Self::Angle,
        Self::OriginX,
        Self::OriginY,
        Self::Softness,
        Self::Frequency,
        Self::Amplitude,
        Self::Intensity,
    ];

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Angle => noop("Angle"),
            Self::OriginX => noop("Origin from the left"),
            Self::OriginY => noop("Origin from the top"),
            Self::Softness => noop("Edge softness"),
            Self::Frequency => noop("Wave frequency"),
            Self::Amplitude => noop("Wave amplitude"),
            Self::Intensity => noop("Intensity"),
        }
    }

    /// wallr clamps the intensity to this range. It documents no bound for the
    /// frequency and amplitude, so theirs keep the effect visible.
    pub(crate) fn range(self) -> (f64, f64) {
        match self {
            Self::Angle => (0.0, 359.0),
            Self::OriginX | Self::OriginY | Self::Amplitude => (0.0, 1.0),
            Self::Softness => (0.0, 0.5),
            Self::Frequency => (0.0, 20.0),
            Self::Intensity => (0.0, 3.0),
        }
    }

    /// wallr's default. The angle has none: without one, the direction or the
    /// origin applies.
    pub(crate) fn default(self) -> Option<f64> {
        match self {
            Self::Angle => None,
            Self::OriginX | Self::OriginY => Some(0.5),
            Self::Softness => Some(0.006),
            Self::Frequency => Some(3.0),
            Self::Amplitude => Some(0.05),
            Self::Intensity => Some(1.0),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Easing {
    Linear,
    EaseIn,
    EaseOut,
    EaseInOut,
    /// wallr's default for every built-in transition.
    #[default]
    Bezier,
}

impl Easing {
    pub(crate) const ALL: [Self; 5] = [
        Self::Bezier,
        Self::Linear,
        Self::EaseIn,
        Self::EaseOut,
        Self::EaseInOut,
    ];

    pub(crate) fn wallr_name(self) -> &'static str {
        match self {
            Self::Linear => "linear",
            Self::EaseIn => "ease_in",
            Self::EaseOut => "ease_out",
            Self::EaseInOut => "ease_in_out",
            Self::Bezier => "bezier",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Linear => noop("Linear"),
            Self::EaseIn => noop("Ease in"),
            Self::EaseOut => noop("Ease out"),
            Self::EaseInOut => noop("Ease in and out"),
            Self::Bezier => noop("Bezier"),
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) enum Direction {
    #[default]
    Left,
    Right,
    Up,
    Down,
}

impl Direction {
    pub(crate) const ALL: [Self; 4] = [Self::Left, Self::Right, Self::Up, Self::Down];

    pub(crate) fn wallr_name(self) -> &'static str {
        match self {
            Self::Left => "left",
            Self::Right => "right",
            Self::Up => "up",
            Self::Down => "down",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Left => noop("Left"),
            Self::Right => noop("Right"),
            Self::Up => noop("Up"),
            Self::Down => noop("Down"),
        }
    }
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;

    #[test]
    fn a_value_equal_to_wallrs_default_is_not_kept() {
        let mut transition = Transition::default();

        transition.set(Parameter::Intensity, Some(2.0));
        transition.set(Parameter::Intensity, Some(1.0));

        assert_eq!(transition, Transition::default());
    }

    #[test]
    fn a_value_outside_wallrs_range_is_brought_back_into_it() {
        let mut transition = Transition::default();

        transition.set(Parameter::Intensity, Some(9.0));

        assert_eq!(transition.value(Parameter::Intensity), Some(3.0));
    }

    #[test]
    fn a_custom_transition_has_only_a_duration() {
        let transition = Transition {
            name: "aurora-reveal".into(),
            ..Transition::default()
        };

        assert!(transition.parameters().is_empty());
        assert!(!transition.has_easing());
        assert!(!transition.has_direction());
    }
}
