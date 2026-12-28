//! One request, one answer, over the daemon socket.

use std::io::{BufRead, BufReader, ErrorKind, Read, Write};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::time::Duration;

use super::protocol::{self, Command, Response, Status};
use super::socket;
use crate::error::{Error, Result};
use crate::i18n::tr;
use crate::state::{Monitor, ScalingMode, Transition, Version};

/// wallr's own bound on an answer.
const MAX_RESPONSE: u64 = 1024 * 1024;
/// Short, so that a stuck daemon is noticed quickly.
const QUERY_TIMEOUT: Duration = Duration::from_secs(5);
/// wallr's own bound: decoding a video and generating a theme take long.
const CHANGE_TIMEOUT: Duration = Duration::from_secs(120);

/// A handle on a daemon socket. It holds no connection: wallr closes each one
/// after a single answer.
pub(crate) struct Client {
    socket: PathBuf,
    query_timeout: Duration,
}

impl Client {
    /// Locate the socket as wallr does. `var` looks up an environment variable.
    pub(super) fn discover(var: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Result<Self> {
        let configured = crate::config::daemon_socket(var)?;
        Ok(Self {
            socket: socket::path(var, configured)?,
            query_timeout: QUERY_TIMEOUT,
        })
    }

    pub(super) fn socket(&self) -> &Path {
        &self.socket
    }

    pub(super) fn status(&self) -> Result<Status> {
        protocol::status(&self.query(&Command::Status)?)
    }

    pub(super) fn version(&self) -> Result<Version> {
        protocol::version(&self.query(&Command::Info)?)
    }

    pub(super) fn monitors(&self) -> Result<Vec<Monitor>> {
        protocol::monitors(&self.query(&Command::MonitorList)?)
    }

    /// The newest history entry of each monitor.
    pub(super) fn last_wallpapers(&self) -> Result<Vec<(String, PathBuf)>> {
        protocol::history(&self.query(&Command::HistoryList { limit: 1 })?)
    }

    /// Display a wallpaper. wallr records it as a permanent choice and runs the
    /// user's hooks: see `docs/wallr-gaps.md`.
    pub(crate) fn preview(
        &self,
        wallpaper: &Path,
        monitor: Option<&str>,
        scaling: ScalingMode,
        fps: Option<u32>,
        transition: &Transition,
        no_theme: bool,
    ) -> Result<()> {
        let path = wallpaper.to_str().ok_or_else(|| Error::UnsendablePath {
            path: wallpaper.display().to_string(),
        })?;
        let command = Command::Preview {
            path,
            monitor,
            scaling_mode: scaling.wallr_name(),
            fps,
            duration_ms: transition.duration_ms,
            no_theme,
            effect: protocol::effect(transition),
        };
        self.send(&command, CHANGE_TIMEOUT).map(drop)
    }

    /// Black out a monitor at once. wallr records nothing and runs no hook.
    pub(super) fn blank(&self, monitor: Option<&str>) -> Result<()> {
        let command = Command::Blank {
            monitor,
            duration_ms: 0,
        };
        self.send(&command, CHANGE_TIMEOUT).map(drop)
    }

    /// Bring back what a blanked monitor displayed.
    pub(super) fn restore(&self, monitor: Option<&str>) -> Result<()> {
        let command = Command::Restore {
            monitor,
            duration_ms: 0,
        };
        self.send(&command, CHANGE_TIMEOUT).map(drop)
    }

    /// Make the daemon read its configuration again. It also runs the user's
    /// reload commands.
    pub(super) fn reload(&self) -> Result<()> {
        self.send(&Command::Reload, CHANGE_TIMEOUT).map(drop)
    }

    fn query(&self, command: &Command<'_>) -> Result<String> {
        self.send(command, self.query_timeout)?
            .ok_or_else(|| Error::UnreadableResponse {
                command: command.name(),
                detail: tr("no text").into(),
            })
    }

    fn send(&self, command: &Command<'_>, timeout: Duration) -> Result<Option<String>> {
        let name = command.name();
        let failed = |source: std::io::Error| match source.kind() {
            // A socket timeout surfaces as either, depending on the platform.
            ErrorKind::WouldBlock | ErrorKind::TimedOut => Error::Timeout { command: name },
            _ => Error::ConnectionLost {
                command: name,
                source,
            },
        };
        let unreadable = |detail: String| Error::UnreadableResponse {
            command: name,
            detail,
        };

        let mut stream =
            UnixStream::connect(&self.socket).map_err(|source| Error::DaemonUnavailable {
                path: self.socket.display().to_string(),
                source,
            })?;
        stream.set_write_timeout(Some(timeout)).map_err(failed)?;
        stream.set_read_timeout(Some(timeout)).map_err(failed)?;

        let mut request = serde_json::to_vec(command).map_err(|error| failed(error.into()))?;
        request.push(b'\n');
        stream.write_all(&request).map_err(failed)?;

        let mut line = Vec::new();
        BufReader::new(stream)
            .take(MAX_RESPONSE + 1)
            .read_until(b'\n', &mut line)
            .map_err(failed)?;
        if line.is_empty() {
            return Err(failed(ErrorKind::UnexpectedEof.into()));
        }
        if line.len() as u64 > MAX_RESPONSE {
            return Err(unreadable(tr("it is larger than 1 MiB").into()));
        }
        let response: Response =
            serde_json::from_slice(&line).map_err(|error| unreadable(error.to_string()))?;

        if response.success {
            return Ok(response.message);
        }
        let message = response.message.unwrap_or_default();
        // How a daemon answers a command added after its release.
        if message.starts_with("invalid IPC command: unknown variant") {
            return Err(Error::UnsupportedCommand { command: name });
        }
        Err(Error::Rejected {
            command: name,
            message,
        })
    }
}

/// A daemon that answers on a temporary socket.
#[cfg(test)]
pub(crate) mod fake {
    use std::os::unix::net::UnixListener;
    use std::sync::Arc;

    use super::*;

    pub(in super::super) struct FakeDaemon {
        pub(super) dir: tempfile::TempDir,
    }

    impl FakeDaemon {
        /// `answer` gets each request line. `None` hangs up without answering.
        pub(in super::super) fn start(
            answer: impl Fn(&str) -> Option<String> + Send + Sync + 'static,
        ) -> Self {
            let daemon = Self {
                dir: tempfile::tempdir().unwrap(),
            };
            serve(&daemon.socket(), Arc::new(answer));
            daemon
        }

        pub(super) fn socket(&self) -> PathBuf {
            self.dir.path().join("wallr.sock")
        }

        pub(in super::super) fn client(&self) -> Client {
            Client {
                socket: self.socket(),
                query_timeout: Duration::from_millis(200),
            }
        }
    }

    pub(crate) type Answer = Arc<dyn Fn(&str) -> Option<String> + Send + Sync>;

    pub(crate) fn serve(socket: &Path, answer: Answer) {
        let listener = UnixListener::bind(socket).unwrap();
        std::thread::spawn(move || {
            for stream in listener.incoming() {
                let mut stream = stream.unwrap();
                let mut request = String::new();
                BufReader::new(&stream).read_line(&mut request).unwrap();
                if let Some(response) = answer(&request) {
                    // The client may hang up first, as with an oversized answer.
                    let _ = stream.write_all(response.as_bytes());
                }
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;
    use std::sync::Arc;

    use super::fake::{FakeDaemon, serve};
    use super::*;

    fn replying(line: &'static str) -> FakeDaemon {
        FakeDaemon::start(move |_| Some(format!("{line}\n")))
    }

    const RUNNING: &str = r#"{"success":true,"message":"wallr daemon running"}"#;

    #[test]
    fn a_listening_daemon_answers() {
        assert!(replying(RUNNING).client().status().is_ok());
    }

    #[test]
    fn a_missing_socket_is_unavailable() {
        let daemon = replying(RUNNING);
        let mut client = daemon.client();
        client.socket = daemon.dir.path().join("none.sock");

        assert!(matches!(
            client.status(),
            Err(Error::DaemonUnavailable { .. })
        ));
    }

    #[test]
    fn a_restarted_daemon_is_reached_again() {
        let daemon = replying(RUNNING);
        let socket = daemon.dir.path().join("restart.sock");
        let mut client = daemon.client();
        client.socket = socket.clone();
        // A dead daemon leaves its socket file behind.
        drop(UnixListener::bind(&socket).unwrap());
        assert!(matches!(
            client.status(),
            Err(Error::DaemonUnavailable { .. })
        ));

        std::fs::remove_file(&socket).unwrap();
        serve(&socket, Arc::new(|_| Some(format!("{RUNNING}\n"))));

        assert!(client.status().is_ok());
    }

    #[test]
    fn a_silent_daemon_times_out() {
        let daemon = FakeDaemon::start(|_| {
            std::thread::sleep(Duration::from_secs(2));
            None
        });

        assert!(matches!(
            daemon.client().status(),
            Err(Error::Timeout { .. })
        ));
    }

    #[test]
    fn a_hang_up_is_a_lost_connection() {
        let daemon = FakeDaemon::start(|_| None);

        assert!(matches!(
            daemon.client().status(),
            Err(Error::ConnectionLost { .. })
        ));
    }

    #[test]
    fn an_oversized_answer_is_refused() {
        let daemon = FakeDaemon::start(|_| Some("x".repeat(MAX_RESPONSE as usize + 2)));

        assert!(matches!(
            daemon.client().status(),
            Err(Error::UnreadableResponse { .. })
        ));
    }

    #[test]
    fn an_answer_that_is_not_json_is_unreadable() {
        assert!(matches!(
            replying("hello").client().status(),
            Err(Error::UnreadableResponse { .. })
        ));
    }

    #[test]
    fn a_refused_command_carries_wallrs_message() {
        let daemon = replying(r#"{"success":false,"message":"playback is paused"}"#);

        let result = daemon.client().reload();

        assert!(
            matches!(result, Err(Error::Rejected { message, .. }) if message == "playback is paused")
        );
    }

    #[test]
    fn an_unknown_command_is_reported_as_unsupported() {
        let daemon = replying(
            r#"{"success":false,"message":"invalid IPC command: unknown variant `reload`"}"#,
        );

        assert!(matches!(
            daemon.client().reload(),
            Err(Error::UnsupportedCommand { command: "reload" })
        ));
    }

    #[test]
    fn a_preview_is_accepted() {
        let daemon = replying(r#"{"success":true,"message":null}"#);

        let result = daemon.client().preview(
            Path::new("/walls/a.jpg"),
            None,
            ScalingMode::Fill,
            None,
            &Transition::default(),
            true,
        );

        assert!(result.is_ok());
    }
}
