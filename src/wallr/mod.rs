//! The only module that talks to the wallr daemon.
//!
//! wallr takes one JSON line per connection, answers with one line and hangs
//! up. It sends no events, so losing and regaining the daemon is only noticed
//! by asking again: see [`poll`].

mod client;
mod protocol;
mod socket;

pub(crate) use client::Client;

use crate::error::{Error, Result};
use crate::state::{Report, Version};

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
