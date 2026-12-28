//! The only module that talks to the wallr daemon.
//!
//! wallr takes one JSON line per connection, answers with one line and hangs
//! up. It sends no events, so losing and regaining the daemon is only noticed
//! by asking again: see [`poll`].

mod client;
mod protocol;
mod socket;

pub(crate) use client::Client;
/// For the widget tests, which need a daemon to talk to.
#[cfg(test)]
pub(crate) use client::fake::serve;

use crate::error::{Error, Result};
use crate::state::{Displayed, Format, Report, Settings, Target, Version};

/// The oldest release with every command wallr-ui sends.
const MINIMUM_VERSION: Version = Version {
    major: 0,
    minor: 9,
    patch: 0,
};

/// Ask the daemon how it is doing.
///
/// Blocking, so call it off the main loop. The socket is located every time, so
/// that a changed configuration takes effect without a restart.
pub(crate) fn poll() -> Result<Report> {
    let var = |name: &str| std::env::var_os(name);
    report(&Client::discover(&var)?)
}

/// What one request to change the monitors led to.
pub(crate) struct Outcome {
    /// What was displayed before, when it was asked for and could be read.
    pub(crate) previous: Option<Displayed>,
    /// Whether the monitors changed, or may have.
    pub(crate) changed: bool,
    pub(crate) result: Result<()>,
}

impl Outcome {
    fn unsent(error: Error) -> Self {
        Self {
            previous: None,
            changed: false,
            result: Err(error),
        }
    }
}

/// Display `settings` on the monitors. Blocking, like [`poll`].
///
/// `read_previous` asks what the preview replaces, which only this moment can
/// tell: wallr records a preview as the current wallpaper.
pub(crate) fn preview(settings: &Settings, read_previous: bool) -> Outcome {
    with_client(|client| send(client, settings, read_previous, false))
}

/// Keep `settings`. wallr has no apply command, so this sends them again, this
/// time generating the theme. Blocking.
pub(crate) fn apply(settings: &Settings, read_previous: bool) -> Outcome {
    with_client(|client| send(client, settings, read_previous, true))
}

/// Bring back what was displayed before. Blocking.
pub(crate) fn restore(restore: &[Settings]) -> Outcome {
    with_client(|client| send_all(client, restore))
}

fn with_client(request: impl FnOnce(&Client) -> Outcome) -> Outcome {
    let var = |name: &str| std::env::var_os(name);
    match Client::discover(&var) {
        Ok(client) => request(&client),
        Err(error) => Outcome::unsent(error),
    }
}

fn send(client: &Client, settings: &Settings, read_previous: bool, theme: bool) -> Outcome {
    let previous = match read_previous.then(|| client.last_wallpapers()).transpose() {
        Ok(previous) => previous,
        // Sending anyway would lose what Cancel has to bring back.
        Err(error) => return Outcome::unsent(error),
    };
    let result = display(client, settings, theme);
    Outcome {
        previous,
        changed: may_have_changed(&result),
        result,
    }
}

/// Every monitor is tried, so that one failure does not leave the others with
/// the cancelled wallpaper. The first error is reported.
fn send_all(client: &Client, restore: &[Settings]) -> Outcome {
    let mut outcome = Outcome {
        previous: None,
        changed: false,
        result: Ok(()),
    };
    for settings in restore {
        // Without a theme: the previews did not replace it.
        let result = display(client, settings, false);
        outcome.changed |= may_have_changed(&result);
        outcome.result = outcome.result.and(result);
    }
    outcome
}

/// wallr refuses most requests before touching a monitor. A render failure and
/// a lost answer can happen after some monitors have changed.
fn may_have_changed(result: &Result<()>) -> bool {
    match result {
        Ok(()) => true,
        Err(Error::Rejected { message, .. }) => message.starts_with("render failed"),
        Err(Error::Timeout { .. } | Error::ConnectionLost { .. }) => true,
        Err(_) => false,
    }
}

fn display(client: &Client, settings: &Settings, theme: bool) -> Result<()> {
    let Some(wallpaper) = settings.wallpaper.as_deref() else {
        return Ok(());
    };
    // wallr keeps the limit with the monitor, so an image must not carry the one
    // chosen for a video.
    let fps = settings
        .fps
        .filter(|_| Format::of(wallpaper).is_some_and(Format::is_video));
    let to = |monitor| client.preview(wallpaper, monitor, settings.scaling, fps, !theme);
    match &settings.target {
        Target::AllMonitors => to(None),
        Target::Monitors(names) => names.iter().try_for_each(|name| to(Some(name.as_str()))),
    }
}

/// Only `status` decides whether the daemon is reachable. The other commands
/// wait for the monitors, which can be busy loading a wallpaper.
fn report(client: &Client) -> Result<Report> {
    let status = client.status()?;
    // Fails when no monitor is connected, which says nothing about the version.
    let version = client.version().ok();
    if let Some(version) = version
        && version < MINIMUM_VERSION
    {
        return Err(Error::UnsupportedVersion {
            version,
            minimum: MINIMUM_VERSION,
        });
    }
    let monitors = client.monitors().ok().map(|mut monitors| {
        // A missing or unreadable history must not hide the monitors.
        for (name, path) in client.last_wallpapers().unwrap_or_default() {
            if let Some(monitor) = monitors.iter_mut().find(|monitor| monitor.name == name) {
                monitor.last_wallpaper = Some(path);
            }
        }
        monitors
    });
    Ok(Report {
        playback: status.playback,
        warning: status.warning,
        version,
        monitors,
    })
}

#[cfg(test)]
mod tests {
    use std::path::PathBuf;
    use std::sync::{Arc, Mutex};

    use pretty_assertions::assert_eq;

    use super::client::fake::FakeDaemon;
    use super::*;
    use crate::state::Playback;

    fn answers(version: &'static str) -> impl Fn(&str) -> Option<String> {
        move |request| {
            let message = if request.contains("\"status\"") {
                "wallr daemon running".to_owned()
            } else if request.contains("\"info\"") {
                format!("wallr v{version}\\n\\noutputs: 1")
            } else if request.contains("\"monitor_list\"") {
                "DP-1: 3840x2160".to_owned()
            } else {
                "[DP-1] #1  1797990315  /walls/a.jpg".to_owned()
            };
            Some(format!("{{\"success\":true,\"message\":\"{message}\"}}\n"))
        }
    }

    #[test]
    fn a_poll_gathers_the_version_and_monitors() {
        let daemon = FakeDaemon::start(answers("0.12.0"));

        let report = report(&daemon.client()).unwrap();

        assert_eq!(report.playback, Playback::Running);
        assert_eq!(report.version.unwrap().to_string(), "0.12.0");
        let monitors = report.monitors.unwrap();
        assert_eq!(
            monitors[0].last_wallpaper,
            Some(PathBuf::from("/walls/a.jpg"))
        );
    }

    #[test]
    fn an_old_daemon_is_reported_as_unsupported() {
        let daemon = FakeDaemon::start(answers("0.8.12"));

        let result = report(&daemon.client());

        assert!(matches!(result, Err(Error::UnsupportedVersion { .. })));
    }

    /// A daemon that records its requests, and answers them with `answer`.
    fn recording(
        answer: impl Fn(&str) -> String + Send + Sync + 'static,
    ) -> (FakeDaemon, Arc<Mutex<Vec<String>>>) {
        let requests = Arc::new(Mutex::new(Vec::new()));
        let record = Arc::clone(&requests);
        let daemon = FakeDaemon::start(move |request| {
            record.lock().unwrap().push(request.trim_end().to_owned());
            Some(format!("{}\n", answer(request)))
        });
        (daemon, requests)
    }

    fn accepting(request: &str) -> String {
        if request.contains("\"history_list\"") {
            r#"{"success":true,"message":"[DP-1] #1  1797990315  /walls/before.jpg"}"#.to_owned()
        } else {
            r#"{"success":true,"message":null}"#.to_owned()
        }
    }

    fn chosen(path: &str) -> Settings {
        Settings {
            wallpaper: Some(PathBuf::from(path)),
            fps: Some(30),
            ..Settings::default()
        }
    }

    #[test]
    fn the_previous_wallpapers_are_read_before_the_preview_is_sent() {
        let (daemon, requests) = recording(accepting);

        let previewed = send(&daemon.client(), &chosen("/walls/a.mp4"), true, false);

        assert!(previewed.result.is_ok());
        assert_eq!(
            previewed.previous,
            Some(vec![(
                "DP-1".to_owned(),
                PathBuf::from("/walls/before.jpg")
            )])
        );
        assert_eq!(
            *requests.lock().unwrap(),
            [
                r#"{"command":"history_list","limit":1}"#,
                r#"{"command":"preview","path":"/walls/a.mp4","monitor":null,"scaling_mode":"fill","fps":30,"duration_ms":300,"no_theme":true}"#,
            ]
        );
    }

    #[test]
    fn an_image_is_sent_without_a_frame_rate() {
        let (daemon, requests) = recording(accepting);

        send(&daemon.client(), &chosen("/walls/a.jpg"), false, false);

        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].contains(r#""fps":null"#));
    }

    #[test]
    fn each_targeted_monitor_gets_the_preview() {
        let (daemon, requests) = recording(accepting);
        let settings = Settings {
            target: Target::Monitors(["DP-1".to_owned(), "DP-2".to_owned()].into()),
            ..chosen("/walls/a.jpg")
        };

        send(&daemon.client(), &settings, false, false);

        let requests = requests.lock().unwrap();
        assert!(requests[0].contains(r#""monitor":"DP-1""#));
        assert!(requests[1].contains(r#""monitor":"DP-2""#));
    }

    #[test]
    fn nothing_is_previewed_when_the_previous_wallpapers_cannot_be_read() {
        let (daemon, requests) =
            recording(|_| r#"{"success":false,"message":"failed to read history"}"#.to_owned());

        let previewed = send(&daemon.client(), &chosen("/walls/a.jpg"), true, false);

        assert!(previewed.result.is_err());
        assert_eq!(previewed.previous, None);
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn applying_generates_the_theme() {
        let (daemon, requests) = recording(accepting);

        send(&daemon.client(), &chosen("/walls/a.jpg"), false, true);

        assert!(requests.lock().unwrap()[0].contains(r#""no_theme":false"#));
    }

    #[test]
    fn a_failed_restore_still_tries_the_other_monitors() {
        let (daemon, requests) = recording(|request| {
            if request.contains("DP-1") {
                r#"{"success":false,"message":"file not found"}"#.to_owned()
            } else {
                r#"{"success":true,"message":null}"#.to_owned()
            }
        });
        let on = |monitor: &str| Settings {
            target: Target::Monitors([monitor.to_owned()].into()),
            ..chosen("/walls/a.jpg")
        };

        let outcome = send_all(&daemon.client(), &[on("DP-1"), on("DP-2")]);

        assert!(outcome.result.is_err());
        assert!(outcome.changed);
        assert_eq!(requests.lock().unwrap().len(), 2);
    }

    #[test]
    fn a_refused_preview_changes_nothing() {
        let (daemon, _) =
            recording(|_| r#"{"success":false,"message":"daemon is paused"}"#.to_owned());

        let outcome = send(&daemon.client(), &chosen("/walls/a.jpg"), false, false);

        assert!(!outcome.changed);
    }

    #[test]
    fn a_failing_monitor_query_leaves_the_daemon_reachable() {
        let daemon = FakeDaemon::start(|request| {
            request
                .contains("\"status\"")
                .then(|| "{\"success\":true,\"message\":\"wallr daemon paused\"}\n".to_owned())
        });

        let report = report(&daemon.client()).unwrap();

        assert_eq!(report.playback, Playback::Paused);
        assert_eq!(report.version, None);
        assert_eq!(report.monitors, None);
    }
}
