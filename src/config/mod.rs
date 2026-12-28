//! The only module that will read or write wallr's configuration file,
//! `~/.config/wallr/config.yaml`.
//!
//! It only reads for now; saving is issue #8. It is kept apart from
//! [`crate::wallr`] because saving is a separate, explicit action: nothing that
//! talks to the daemon may write the file.

use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::PathBuf;

use serde::Deserialize;

use crate::error::{Error, Result};

/// The settings wallr-ui reads. Unknown ones are ignored, so that a setting
/// added by a new wallr release does not break wallr-ui.
#[derive(Deserialize)]
struct Config {
    daemon: Option<Daemon>,
}

#[derive(Deserialize)]
struct Daemon {
    socket: Option<String>,
}

/// The `daemon.socket` setting, or `None` when wallr's default applies.
///
/// `var` looks up an environment variable.
pub(crate) fn daemon_socket(var: &dyn Fn(&str) -> Option<OsString>) -> Result<Option<String>> {
    let Some(path) = config_path(var) else {
        return Ok(None);
    };
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        // wallr runs on its defaults without a file, so this is not a problem.
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(None),
        Err(source) => {
            return Err(Error::Io {
                path: path.display().to_string(),
                source,
            });
        }
    };
    // `Option`, because an empty or comment-only file is a null document.
    let config: Option<Config> =
        noyalib::from_str(&content).map_err(|source| Error::InvalidConfig {
            path: path.display().to_string(),
            source,
        })?;
    Ok(config
        .and_then(|config| config.daemon)
        .and_then(|daemon| daemon.socket))
}

/// Where wallr looks for its file, in wallr's order of precedence.
fn config_path(var: &dyn Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    if let Some(path) = var("WALLR_CONFIG") {
        return Some(path.into());
    }
    if let Some(dir) = var("XDG_CONFIG_HOME") {
        return Some(PathBuf::from(dir).join("wallr/config.yaml"));
    }
    var("HOME").map(|home| PathBuf::from(home).join(".config/wallr/config.yaml"))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    fn read(content: &str) -> Result<Option<String>> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        std::fs::write(&path, content).unwrap();
        daemon_socket(&|name| (name == "WALLR_CONFIG").then(|| path.clone().into()))
    }

    #[rstest]
    #[case::empty("", None)]
    #[case::comments_only("# nothing yet\n", None)]
    #[case::other_settings("wallpaper:\n  default: a.png\n", None)]
    #[case::daemon_without_socket("daemon:\n  max_fps: 30\n", None)]
    #[case::unquoted("daemon:\n  socket: /tmp/w.sock\n", Some("/tmp/w.sock"))]
    #[case::quoted("daemon:\n  socket: \"/tmp/w.sock\"\n", Some("/tmp/w.sock"))]
    #[case::variable(
        "daemon:\n  socket: ${XDG_RUNTIME_DIR}/w.sock\n",
        Some("${XDG_RUNTIME_DIR}/w.sock")
    )]
    fn the_socket_setting_is_read(#[case] content: &str, #[case] expected: Option<&str>) {
        assert_eq!(read(content).unwrap().as_deref(), expected);
    }

    #[test]
    fn invalid_yaml_is_reported() {
        assert!(matches!(
            read("daemon: [unclosed\n"),
            Err(Error::InvalidConfig { .. })
        ));
    }

    #[test]
    fn a_missing_file_means_the_default() {
        let dir = tempfile::tempdir().unwrap();

        let socket = daemon_socket(&|name| (name == "HOME").then(|| dir.path().into()));

        assert_eq!(socket.unwrap(), None);
    }

    #[rstest]
    #[case::explicit(&["WALLR_CONFIG", "XDG_CONFIG_HOME", "HOME"], "/WALLR_CONFIG")]
    #[case::xdg(&["XDG_CONFIG_HOME", "HOME"], "/XDG_CONFIG_HOME/wallr/config.yaml")]
    #[case::home(&["HOME"], "/HOME/.config/wallr/config.yaml")]
    fn the_file_is_located_like_wallr_does(#[case] set: &[&str], #[case] expected: &str) {
        let path = config_path(&|name| set.contains(&name).then(|| format!("/{name}").into()));

        assert_eq!(path, Some(PathBuf::from(expected)));
    }
}
