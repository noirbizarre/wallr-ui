//! wallr's commands, and the readers for its answers.
//!
//! The answers are text written for people, so every reader reports what it
//! cannot read instead of guessing. See `docs/wallr-gaps.md`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::i18n::trf;
use crate::state::{Monitor, Parameter, Playback, Transition, Version};
use serde_json::{Map, Value, json};

#[derive(Debug, Serialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub(super) enum Command<'a> {
    Status,
    Info,
    MonitorList,
    HistoryList {
        limit: usize,
    },
    Preview {
        path: &'a str,
        monitor: Option<&'a str>,
        scaling_mode: &'static str,
        fps: Option<u32>,
        duration_ms: u32,
        no_theme: bool,
        /// Absent for wallr's own default.
        #[serde(skip_serializing_if = "Option::is_none")]
        effect: Option<Value>,
    },
    Blank {
        monitor: Option<&'a str>,
        duration_ms: u32,
    },
    Restore {
        monitor: Option<&'a str>,
        duration_ms: u32,
    },
    Reload,
}

impl Command<'_> {
    /// The name on the wire, used in diagnostics.
    pub(super) fn name(&self) -> &'static str {
        match self {
            Self::Status => "status",
            Self::Info => "info",
            Self::MonitorList => "monitor_list",
            Self::HistoryList { .. } => "history_list",
            Self::Preview { .. } => "preview",
            Self::Blank { .. } => "blank",
            Self::Restore { .. } => "restore",
            Self::Reload => "reload",
        }
    }
}

/// The `effect` of a request, as wallr reads it: a name, or a name with its
/// settings.
pub(super) fn effect(transition: &Transition) -> Option<Value> {
    if transition.is_wallr_default() {
        return None;
    }
    if transition.is_custom() {
        return Some(Value::from(transition.name.as_str()));
    }
    let mut settings = Map::new();
    settings.insert("easing".into(), transition.easing.wallr_name().into());
    if transition.has_direction() {
        let direction = transition.direction.wallr_name();
        settings.insert("direction".into(), direction.into());
    }
    let parameters = transition.parameters();
    for &parameter in parameters {
        let key = match parameter {
            Parameter::Angle => "angle",
            Parameter::Softness => "softness",
            Parameter::Frequency => "frequency",
            Parameter::Amplitude => "amplitude",
            Parameter::Intensity => "intensity",
            // Sent together, below.
            Parameter::OriginX | Parameter::OriginY => continue,
        };
        if let Some(value) = transition.value(parameter) {
            settings.insert(key.into(), value.into());
        }
    }
    let x = transition.value(Parameter::OriginX);
    let y = transition.value(Parameter::OriginY);
    if parameters.contains(&Parameter::OriginX) && (x.is_some() || y.is_some()) {
        let origin = json!({ "custom": [x.unwrap_or(0.5), y.unwrap_or(0.5)] });
        settings.insert("origin".into(), origin);
    }
    let mut effect = Map::new();
    effect.insert(transition.name.clone(), settings.into());
    Some(effect.into())
}

#[derive(Debug, Deserialize)]
pub(super) struct Response {
    pub(super) success: bool,
    pub(super) message: Option<String>,
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Status {
    pub(super) playback: Playback,
    pub(super) warning: Option<String>,
}

fn unreadable(command: &'static str, detail: &str) -> Error {
    Error::UnreadableResponse {
        command,
        detail: trf("unexpected text `{text}`", &[("text", detail)]),
    }
}

pub(super) fn status(message: &str) -> Result<Status> {
    let (first, rest) = message.split_once('\n').unwrap_or((message, ""));
    let playback = match first {
        "wallr daemon running" => Playback::Running,
        "wallr daemon paused" => Playback::Paused,
        other => return Err(unreadable("status", other)),
    };
    Ok(Status {
        playback,
        warning: rest.strip_prefix("warning: ").map(str::to_owned),
    })
}

/// The version on the first line of `info`.
pub(super) fn version(message: &str) -> Result<Version> {
    let first = message.lines().next().unwrap_or_default();
    let parse = || {
        let mut parts = first.strip_prefix("wallr v")?.split('.');
        let major = parts.next()?.parse().ok()?;
        let minor = parts.next()?.parse().ok()?;
        // A pre-release suffix does not change which commands exist.
        let patch = parts.next()?.split('-').next()?.parse().ok()?;
        Some(Version {
            major,
            minor,
            patch,
        })
    };
    parse().ok_or_else(|| unreadable("info", first))
}

/// Lines such as `DP-1: 3840x2160`.
pub(super) fn monitors(message: &str) -> Result<Vec<Monitor>> {
    if message == "no monitors connected" {
        return Ok(Vec::new());
    }
    message
        .lines()
        .map(|line| {
            let parse = || {
                let (name, size) = line.rsplit_once(": ")?;
                let (width, height) = size.split_once('x')?;
                Some(Monitor {
                    name: name.to_owned(),
                    width: width.parse().ok()?,
                    height: height.parse().ok()?,
                    last_wallpaper: None,
                })
            };
            parse().ok_or_else(|| unreadable("monitor_list", line))
        })
        .collect()
}

/// The monitor and path of each `[DP-1] #1  <timestamp>  <path>` line.
pub(super) fn history(message: &str) -> Result<Vec<(String, PathBuf)>> {
    if message == "no wallpaper history" {
        return Ok(Vec::new());
    }
    message
        .lines()
        .map(|line| {
            let parse = || {
                let (monitor, entry) = line.strip_prefix('[')?.split_once("] #")?;
                let (_index, entry) = entry.split_once("  ")?;
                // Split once only: the path may itself hold double spaces.
                let (_timestamp, path) = entry.split_once("  ")?;
                Some((monitor.to_owned(), PathBuf::from(path)))
            };
            parse().ok_or_else(|| unreadable("history_list", line))
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use crate::state::ScalingMode;
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    #[rstest]
    #[case::running("wallr daemon running", Playback::Running, None)]
    #[case::paused_with_warning(
        "wallr daemon paused\nwarning: matugen failed",
        Playback::Paused,
        Some("matugen failed")
    )]
    fn a_status_is_read(
        #[case] message: &str,
        #[case] playback: Playback,
        #[case] warning: Option<&str>,
    ) {
        let expected = Status {
            playback,
            warning: warning.map(str::to_owned),
        };

        assert_eq!(status(message).unwrap(), expected);
    }

    #[test]
    fn the_version_is_read_from_info() {
        let message = "wallr v0.12.0\n\noutputs: 3\n  - DP-1";

        assert_eq!(version(message).unwrap().to_string(), "0.12.0");
    }

    #[test]
    fn monitors_are_read() {
        let monitors = monitors("DP-1: 3840x2160\neDP-1: 1920x1200").unwrap();

        let sizes: Vec<_> = monitors
            .iter()
            .map(|m| (m.name.as_str(), m.width, m.height))
            .collect();
        assert_eq!(sizes, [("DP-1", 3840, 2160), ("eDP-1", 1920, 1200)]);
    }

    #[test]
    fn history_paths_keep_their_spaces() {
        let entries = history("[DP-1] #1  1797990315  /walls/two  spaces.jpg").unwrap();

        assert_eq!(
            entries,
            [("DP-1".to_owned(), PathBuf::from("/walls/two  spaces.jpg"))]
        );
    }

    #[test]
    fn empty_answers_are_empty_lists() {
        assert!(monitors("no monitors connected").unwrap().is_empty());
        assert!(history("no wallpaper history").unwrap().is_empty());
    }

    #[test]
    fn unexpected_text_is_reported() {
        assert!(status("wallr daemon sleeping").is_err());
        assert!(version("wallr dev").is_err());
        assert!(monitors("DP-1 3840x2160").is_err());
        assert!(history("DP-1 /walls/a.jpg").is_err());
    }

    #[test]
    fn a_preview_is_sent_as_wallr_expects_it() {
        let command = Command::Preview {
            path: "/walls/a.jpg",
            monitor: Some("DP-1"),
            scaling_mode: ScalingMode::Fit.wallr_name(),
            fps: Some(30),
            duration_ms: 300,
            no_theme: true,
            effect: None,
        };

        assert_eq!(
            serde_json::to_string(&command).unwrap(),
            r#"{"command":"preview","path":"/walls/a.jpg","monitor":"DP-1","scaling_mode":"fit","fps":30,"duration_ms":300,"no_theme":true}"#
        );
    }

    #[test]
    fn a_transition_is_sent_with_its_settings_only() {
        let mut transition = Transition::default();
        transition.name = "grow".into();
        transition.set(Parameter::OriginX, Some(0.25));
        // A setting of another transition must not be sent.
        transition.set(Parameter::Intensity, Some(2.0));

        assert_eq!(
            effect(&transition),
            Some(json!({"grow": {"easing": "bezier", "origin": {"custom": [0.25, 0.5]}}}))
        );
    }

    #[test]
    fn wallrs_default_transition_and_a_custom_one_need_no_settings() {
        let mut custom = Transition::default();
        custom.name = "aurora-reveal".into();

        assert_eq!(effect(&Transition::default()), None);
        assert_eq!(effect(&custom), Some(json!("aurora-reveal")));
    }
}
