//! The only module that talks to the wallr daemon.
//!
//! It only checks that the daemon is listening. Commands, the `daemon.socket`
//! setting and reconnection are issue #4.

use std::ffi::OsString;
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};

use crate::error::{Error, Result};

/// Check that a daemon is listening on wallr's default socket.
///
/// Blocking, so call it off the main loop.
pub(crate) fn check() -> Result<()> {
    probe(&socket_path(std::env::var_os("XDG_RUNTIME_DIR"))?)
}

fn socket_path(runtime_dir: Option<OsString>) -> Result<PathBuf> {
    runtime_dir
        // An empty value would turn into a path in the working directory.
        .filter(|dir| !dir.is_empty())
        .map(|dir| Path::new(&dir).join("wallr.sock"))
        .ok_or(Error::NoRuntimeDir)
}

/// Connect and hang up. A socket file alone proves nothing, because a crashed
/// daemon leaves it behind; wallr ignores a client that sends nothing.
fn probe(path: &Path) -> Result<()> {
    UnixStream::connect(path)
        .map(drop)
        .map_err(|source| Error::DaemonUnavailable {
            path: path.display().to_string(),
            source,
        })
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;

    use rstest::rstest;

    use super::*;

    #[test]
    fn a_listening_daemon_is_reachable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wallr.sock");
        let _listener = UnixListener::bind(&path).unwrap();

        assert!(probe(&path).is_ok());
    }

    #[test]
    fn a_missing_socket_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();

        let result = probe(&dir.path().join("wallr.sock"));

        assert!(matches!(result, Err(Error::DaemonUnavailable { .. })));
    }

    #[test]
    fn a_socket_left_by_a_dead_daemon_is_unavailable() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wallr.sock");
        drop(UnixListener::bind(&path).unwrap());

        let result = probe(&path);

        assert!(matches!(result, Err(Error::DaemonUnavailable { .. })));
    }

    #[rstest]
    #[case::unset(None)]
    #[case::empty(Some(OsString::new()))]
    fn a_session_without_a_runtime_directory_is_reported(#[case] dir: Option<OsString>) {
        assert!(matches!(socket_path(dir), Err(Error::NoRuntimeDir)));
    }
}
