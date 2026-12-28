//! wallr's commands, and the readers for its answers.
//!
//! The answers are text written for people, so every reader reports what it
//! cannot read instead of guessing. See `docs/wallr-gaps.md`.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};

use crate::error::{Error, Result};
use crate::state::{Monitor, Playback, ScalingMode, Version};

#[derive(Debug, Serialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub(super) enum Command<'a> {
    Status,
    Info,
    MonitorList,
    HistoryList {
        limit: usize,
    },
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "sent by the draft preview, issue #6")
    )]
    Preview {
        path: &'a str,
        monitor: Option<&'a str>,
        scaling_mode: &'static str,
        no_theme: bool,
    },
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "sent after saving the configuration, issue #8")
    )]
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
            Self::Reload => "reload",
        }
    }
}

#[derive(Debug, Deserialize)]
pub(super) struct Response {
    pub(super) success: bool,
    pub(super) message: Option<String>,
}

#[cfg_attr(
    not(test),
    expect(dead_code, reason = "used by the draft preview, issue #6")
)]
pub(super) fn scaling_mode(mode: ScalingMode) -> &'static str {
    match mode {
        ScalingMode::Fill => "fill",
        ScalingMode::Fit => "fit",
        ScalingMode::Stretch => "stretch",
        ScalingMode::Center => "center",
        ScalingMode::Tile => "tile",
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Status {
    pub(super) playback: Playback,
    pub(super) warning: Option<String>,
}

fn unreadable(command: &'static str, detail: &str) -> Error {
    Error::UnreadableResponse {
        command,
        detail: format!("unexpected text `{detail}`"),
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
            scaling_mode: scaling_mode(ScalingMode::Fit),
            no_theme: true,
        };

        assert_eq!(
            serde_json::to_string(&command).unwrap(),
            r#"{"command":"preview","path":"/walls/a.jpg","monitor":"DP-1","scaling_mode":"fit","no_theme":true}"#
        );
    }
}
