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

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::PathBuf;

use crate::error::{Error, Result};
use crate::state::{Displayed, MINIMUM_VERSION, Report, Request};

/// One look at the daemon.
pub(crate) struct Poll {
    /// Where it was looked for, when that can be worked out.
    pub(crate) socket: Option<PathBuf>,
    pub(crate) report: Result<Report>,
}

/// Ask the daemon how it is doing.
///
/// Blocking, so call it off the main loop. The socket is located every time, so
/// that a changed configuration takes effect without a restart.
pub(crate) fn poll() -> Poll {
    let var = |name: &str| std::env::var_os(name);
    match Client::discover(&var) {
        Ok(client) => Poll {
            socket: Some(client.socket().to_path_buf()),
            report: report(&client).map_err(|error| explain(error, &var)),
        },
        Err(error) => Poll {
            socket: None,
            report: Err(error),
        },
    }
}

/// Tell a daemon that is not started from a wallr that is not installed.
fn explain(error: Error, var: &dyn Fn(&str) -> Option<OsString>) -> Error {
    match error {
        // Without any socket file: a dead daemon leaves one behind, which
        // shows that wallr is there.
        Error::DaemonUnavailable { path, source }
            if source.kind() == ErrorKind::NotFound && !installed(var) =>
        {
            Error::NotInstalled { path }
        }
        error => error,
    }
}

/// Whether there is a `wallr` command in `PATH`. Without a `PATH`, this cannot
/// be told, so it is assumed.
fn installed(var: &dyn Fn(&str) -> Option<OsString>) -> bool {
    var("PATH")
        .is_none_or(|path| std::env::split_paths(&path).any(|dir| dir.join("wallr").is_file()))
}

/// What a batch of requests to change the monitors led to.
pub(crate) struct Outcome {
    /// What was displayed before, when it was asked for and could be read.
    pub(crate) previous: Option<Displayed>,
    /// One answer for each request, in order, or why none was sent.
    pub(crate) answers: Result<Vec<Answer>>,
}

/// How wallr answered one request.
pub(crate) struct Answer {
    /// Whether the monitors changed, or may have.
    pub(crate) changed: bool,
    pub(crate) result: Result<()>,
}

impl Outcome {
    fn unsent(error: Error) -> Self {
        Self {
            previous: None,
            answers: Err(error),
        }
    }
}

/// Display `requests` on the monitors. Blocking, like [`poll`].
///
/// wallr has no apply or cancel command, so both are previews too.
///
/// `read_previous` asks what the preview replaces, which only this moment can
/// tell: wallr records a preview as the current wallpaper.
pub(crate) fn send(requests: &[Request], read_previous: bool) -> Outcome {
    let var = |name: &str| std::env::var_os(name);
    match Client::discover(&var) {
        Ok(client) => send_with(&client, requests, read_previous),
        Err(error) => Outcome::unsent(error),
    }
}

/// Make the daemon read its configuration again. Blocking, like [`poll`].
pub(crate) fn reload() -> Result<()> {
    let var = |name: &str| std::env::var_os(name);
    Client::discover(&var)?.reload()
}

/// Every request is tried, so that one failure does not leave the other monitors
/// unchanged.
fn send_with(client: &Client, requests: &[Request], read_previous: bool) -> Outcome {
    let previous = match read_previous.then(|| client.last_wallpapers()).transpose() {
        Ok(previous) => previous,
        // Sending anyway would lose what Cancel has to bring back.
        Err(error) => return Outcome::unsent(error),
    };
    let answers = requests
        .iter()
        .map(|request| {
            if request.blank {
                return replay(client, request);
            }
            let result = display(client, request);
            Answer {
                changed: may_have_changed(&result),
                result,
            }
        })
        .collect();
    Outcome {
        previous,
        answers: Ok(answers),
    }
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

/// Blank the monitor, then display the wallpaper with its transition.
fn replay(client: &Client, request: &Request) -> Answer {
    let monitor = request.monitor.as_deref();
    if let Err(error) = client.blank(monitor) {
        let result = Err(error);
        return Answer {
            changed: may_have_changed(&result),
            result,
        };
    }
    let result = display(client, request);
    if result.is_err() {
        // Best effort: the first error is the one worth reporting.
        let _ = client.restore(monitor);
    }
    Answer {
        changed: true,
        result,
    }
}

fn display(client: &Client, request: &Request) -> Result<()> {
    let choice = &request.choice;
    let Some(wallpaper) = choice.wallpaper.as_deref() else {
        return Ok(());
    };
    client.preview(
        wallpaper,
        request.monitor.as_deref(),
        choice.scaling,
        choice.video_fps(),
        &request.transition,
        !request.theme,
    )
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
    use crate::state::{Choice, Playback};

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
    fn a_missing_socket_without_a_wallr_command_means_not_installed() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().as_os_str().to_owned();
        let missing = || Error::DaemonUnavailable {
            path: "/run/wallr.sock".into(),
            source: ErrorKind::NotFound.into(),
        };
        let var = |_: &str| Some(path.clone());

        assert!(matches!(
            explain(missing(), &var),
            Error::NotInstalled { .. }
        ));

        std::os::unix::fs::symlink("/bin/sh", dir.path().join("wallr")).unwrap();

        assert!(matches!(
            explain(missing(), &var),
            Error::DaemonUnavailable { .. }
        ));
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

    fn chosen(monitor: Option<&str>, path: &str) -> Request {
        let choice = Choice {
            wallpaper: Some(PathBuf::from(path)),
            fps: Some(30),
            ..Choice::default()
        };
        Request::new(monitor, &choice)
    }

    fn answers_of(outcome: Outcome) -> Vec<Answer> {
        outcome.answers.unwrap()
    }

    #[test]
    fn the_previous_wallpapers_are_read_before_the_preview_is_sent() {
        let (daemon, requests) = recording(accepting);

        let previewed = send_with(&daemon.client(), &[chosen(None, "/walls/a.mp4")], true);

        assert_eq!(
            previewed.previous,
            Some(vec![(
                "DP-1".to_owned(),
                PathBuf::from("/walls/before.jpg")
            )])
        );
        assert!(answers_of(previewed)[0].result.is_ok());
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

        send_with(&daemon.client(), &[chosen(None, "/walls/a.jpg")], false);

        let requests = requests.lock().unwrap();
        assert_eq!(requests.len(), 1);
        assert!(requests[0].contains(r#""fps":null"#));
    }

    #[test]
    fn each_targeted_monitor_gets_the_preview() {
        let (daemon, requests) = recording(accepting);

        send_with(
            &daemon.client(),
            &[
                chosen(Some("DP-1"), "/walls/a.jpg"),
                chosen(Some("DP-2"), "/walls/b.jpg"),
            ],
            false,
        );

        let requests = requests.lock().unwrap();
        assert!(requests[0].contains(r#""monitor":"DP-1""#));
        assert!(requests[1].contains(r#""monitor":"DP-2""#));
    }

    #[test]
    fn nothing_is_previewed_when_the_previous_wallpapers_cannot_be_read() {
        let (daemon, requests) =
            recording(|_| r#"{"success":false,"message":"failed to read history"}"#.to_owned());

        let previewed = send_with(&daemon.client(), &[chosen(None, "/walls/a.jpg")], true);

        assert!(previewed.answers.is_err());
        assert_eq!(previewed.previous, None);
        assert_eq!(requests.lock().unwrap().len(), 1);
    }

    #[test]
    fn a_request_with_a_theme_asks_wallr_to_generate_it() {
        let (daemon, requests) = recording(accepting);
        let request = Request {
            theme: true,
            ..chosen(None, "/walls/a.jpg")
        };

        send_with(&daemon.client(), &[request], false);

        assert!(requests.lock().unwrap()[0].contains(r#""no_theme":false"#));
    }

    #[test]
    fn a_failed_request_still_tries_the_other_monitors() {
        let (daemon, requests) = recording(|request| {
            if request.contains("DP-1") {
                r#"{"success":false,"message":"file not found"}"#.to_owned()
            } else {
                r#"{"success":true,"message":null}"#.to_owned()
            }
        });

        let answers = answers_of(send_with(
            &daemon.client(),
            &[
                chosen(Some("DP-1"), "/walls/a.jpg"),
                chosen(Some("DP-2"), "/walls/a.jpg"),
            ],
            false,
        ));

        assert!(answers[0].result.is_err());
        assert!(!answers[0].changed);
        assert!(answers[1].changed);
        assert_eq!(requests.lock().unwrap().len(), 2);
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

    #[test]
    fn a_transition_is_played_from_a_blanked_monitor() {
        let (daemon, requests) = recording(accepting);
        let request = Request {
            blank: true,
            ..chosen(Some("DP-1"), "/walls/a.jpg")
        };

        send_with(&daemon.client(), &[request], false);

        let requests = requests.lock().unwrap();
        assert_eq!(
            requests[0],
            r#"{"command":"blank","monitor":"DP-1","duration_ms":0}"#
        );
        assert!(requests[1].contains(r#""command":"preview""#));
        assert_eq!(requests.len(), 2);
    }

    #[test]
    fn a_monitor_is_not_left_blank_when_the_wallpaper_is_refused() {
        let (daemon, requests) = recording(|request| {
            if request.contains("\"preview\"") {
                r#"{"success":false,"message":"file not found"}"#.to_owned()
            } else {
                r#"{"success":true,"message":null}"#.to_owned()
            }
        });
        let request = Request {
            blank: true,
            ..chosen(None, "/walls/a.jpg")
        };

        let answers = answers_of(send_with(&daemon.client(), &[request], false));

        assert!(answers[0].result.is_err());
        assert!(requests.lock().unwrap()[2].contains(r#""command":"restore""#));
    }
}
