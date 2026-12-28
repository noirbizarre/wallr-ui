//! The only module that reads or writes wallr's configuration file,
//! `~/.config/wallr/config.yaml`.
//!
//! It is kept apart from [`crate::wallr`] because saving is a separate,
//! explicit action: nothing that talks to the daemon may write the file.

use std::collections::BTreeMap;
use std::ffi::OsString;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use noyalib::cst::parse_document;
use noyalib::{Mapping, Value};
use serde::Deserialize;

use crate::error::{Error, Result};
use crate::files;
use crate::state::{BUILT_IN, ImageEffect, Settings, Values};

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

/// The image effects of wallr's file, with wallr's defaults for the missing
/// ones. Blocking.
pub(crate) fn image_effects(var: &dyn Fn(&str) -> Option<OsString>) -> Result<Values> {
    let path = config_path(var).ok_or(Error::NoConfigPath)?;
    let shown = || path.display().to_string();
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(Error::Io {
                path: shown(),
                source,
            });
        }
    };
    let file: Option<Value> =
        noyalib::from_str(&content).map_err(|source| Error::InvalidConfig {
            path: shown(),
            source,
        })?;
    let section = file.as_ref().and_then(|file| file.get("effects"));
    let mut values = Values::default();
    for effect in ImageEffect::ALL {
        if let Some(value) = section
            .and_then(|section| section.get(effect.key()))
            .and_then(Value::as_f64)
        {
            values.set(effect, value);
        }
    }
    Ok(values)
}

/// The names of the shader transitions in wallr's effects folder. Blocking.
///
/// A folder that cannot be read lists nothing: the built-in transitions remain.
pub(crate) fn custom_transitions(var: &dyn Fn(&str) -> Option<OsString>) -> Vec<String> {
    // Where wallr looks, which `WALLR_CONFIG` does not move.
    let config = var("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".config")));
    let Some(entries) = config.and_then(|dir| std::fs::read_dir(dir.join("wallr/effects")).ok())
    else {
        return Vec::new();
    };
    let mut names: Vec<_> = entries
        .filter_map(std::result::Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "wgsl"))
        .filter_map(|path| path.file_stem()?.to_str().map(str::to_owned))
        .filter(|name| is_custom_name(name))
        .collect();
    names.sort();
    names
}

/// wallr's rule for the file name of a custom effect.
fn is_custom_name(name: &str) -> bool {
    // Names wallr reads as something else.
    const ALIASES: [&str; 18] = [
        "simple",
        "left",
        "right",
        "top",
        "bottom",
        "center",
        "any",
        "random",
        "liquid-glass",
        "cross-zoom",
        "rgb-glitch",
        "liquid-warp",
        "light-sweep",
        "mosaic-dissolve",
        "ripple-wipe",
        "edge-trace",
        "character-trace",
        "organic-colony",
    ];
    name.len() <= 64
        && name.starts_with(|c: char| c.is_ascii_lowercase())
        && name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        && !name.ends_with('-')
        && !name.contains("--")
        && !ALIASES.contains(&name)
        && !BUILT_IN.iter().any(|&(built_in, _)| built_in == name)
}

/// Write `settings` and `effects` to wallr's file, leaving everything else in
/// it as it was, comments included. Blocking.
///
/// A monitor with its own wallpaper gets a `file` in `wallpaper.monitors`. The
/// `file` of a `connected` monitor without one is removed, because it would
/// otherwise keep the monitor from displaying `wallpaper.default`.
pub(crate) fn save(
    settings: Option<&Settings>,
    connected: &[String],
    effects: &[(ImageEffect, f64)],
    var: &dyn Fn(&str) -> Option<OsString>,
) -> Result<()> {
    let settings = settings.filter(|settings| settings.has_wallpaper());
    if settings.is_none() && effects.is_empty() {
        return Ok(());
    }
    let all = settings.map(|settings| &settings.all);
    let default = all
        .and_then(|all| all.wallpaper.as_deref())
        .map(savable)
        .transpose()?;
    // Every path is checked before the file is touched.
    let files = settings
        .map(|settings| monitor_files(settings, connected))
        .transpose()?
        .unwrap_or_default();
    let path = config_path(var).ok_or(Error::NoConfigPath)?;
    let shown = || path.display().to_string();
    // Read again at every save, so that changes made since are kept.
    let content = match std::fs::read_to_string(&path) {
        Ok(content) => content,
        Err(error) if error.kind() == ErrorKind::NotFound => String::new(),
        Err(source) => {
            return Err(Error::Io {
                path: shown(),
                source,
            });
        }
    };
    // Rewriting a file that wallr cannot read would hide the user's mistake.
    noyalib::from_str::<Option<Value>>(&content).map_err(|source| Error::InvalidConfig {
        path: shown(),
        source,
    })?;

    let mut values = Vec::new();
    if let (Some(default), Some(all)) = (default, all) {
        values.push(("wallpaper", "default", Value::from(default)));
        values.push(("wallpaper", "mode", Value::from(all.scaling.wallr_name())));
    }
    if let Some(fps) = all.and_then(|all| all.video_fps()) {
        values.push(("daemon", "max_fps", Value::from(i64::from(fps))));
    }
    for &(effect, value) in effects {
        values.push(("effects", effect.key(), Value::from(value)));
    }
    let edited = edit(&content, &values)
        .and_then(|content| edit_monitors(&content, &files))
        .map_err(|source| Error::ConfigNotEditable {
            path: shown(),
            source,
        })?;
    files::replace(&path, edited.as_bytes()).map_err(|source| Error::ConfigNotSaved {
        path: shown(),
        source,
    })
}

/// The `file` of each monitor to change: `None` to remove it.
fn monitor_files<'a>(
    settings: &'a Settings,
    connected: &'a [String],
) -> Result<BTreeMap<&'a str, Option<&'a str>>> {
    let default = settings.all.wallpaper.as_deref();
    let mut files = BTreeMap::new();
    for name in connected.iter().chain(settings.monitors.keys()) {
        match settings.on(name).wallpaper.as_deref() {
            Some(own) if Some(own) != default => {
                files.insert(name.as_str(), Some(savable(own)?));
            }
            // Without a default there is nothing to replace the file with.
            _ if default.is_some() && connected.contains(name) => {
                files.insert(name.as_str(), None);
            }
            _ => {}
        }
    }
    Ok(files)
}

/// Set or remove the `file` of monitors in the `wallpaper.monitors` list.
fn edit_monitors(content: &str, files: &BTreeMap<&str, Option<&str>>) -> noyalib::Result<String> {
    const LIST: &str = "wallpaper.monitors";
    let mut document = parse_document(content)?;
    for (&name, &file) in files {
        let list = document
            .as_value()
            .get("wallpaper")
            .and_then(|wallpaper| wallpaper.get("monitors"))
            .cloned();
        let entries = list.as_ref().and_then(Value::as_sequence);
        let found = entries.and_then(|entries| {
            entries
                .iter()
                .position(|entry| entry.get("name").and_then(Value::as_str) == Some(name))
        });
        match (found, file) {
            (Some(index), Some(file)) => {
                document.set_path(&format!("{LIST}[{index}].file"), &Value::from(file))?;
            }
            (Some(index), None) => {
                if entries.is_some_and(|entries| entries[index].get("file").is_some()) {
                    document.remove(&format!("{LIST}[{index}].file"))?;
                }
            }
            (None, Some(file)) => {
                let entry: Value = [("name", name), ("file", file)]
                    .into_iter()
                    .map(|(key, value)| (key.to_owned(), Value::from(value)))
                    .collect::<Mapping>()
                    .into();
                if entries.is_some_and(|entries| !entries.is_empty()) {
                    document.push_back_value(LIST, &entry)?;
                } else if list.is_some() {
                    document.grow_value(LIST, &Value::Sequence(vec![entry]))?;
                } else if matches!(document.as_value().get("wallpaper"), Some(Value::Null)) {
                    // A section whose keys are all commented out, which only
                    // `edit` can fill.
                    let empty = edit(
                        &document.to_string(),
                        &[("wallpaper", "monitors", Value::Sequence(Vec::new()))],
                    )?;
                    document = parse_document(&empty)?;
                    document.grow_value(LIST, &Value::Sequence(vec![entry]))?;
                } else {
                    document.set_path(LIST, &Value::Sequence(vec![entry]))?;
                }
            }
            (None, None) => {}
        }
    }
    Ok(document.to_string())
}

/// wallr expands `$NAME` and `${NAME}` in the paths of its file, and has no way
/// to escape them.
fn savable(wallpaper: &Path) -> Result<&str> {
    let expanded = |text: &str| {
        text.split('$').skip(1).any(|after| {
            after.starts_with(|c: char| c.is_ascii_alphanumeric() || c == '_' || c == '{')
        })
    };
    wallpaper
        .to_str()
        .filter(|text| !expanded(text))
        .ok_or_else(|| Error::UnsavableWallpaper {
            path: wallpaper.display().to_string(),
        })
}

/// Set each `section.key` of `values` in the YAML `content`.
fn edit(content: &str, values: &[(&str, &str, Value)]) -> noyalib::Result<String> {
    let mut document = parse_document(content)?;
    let newline = if content.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    for (section, key, value) in values {
        let empty = matches!(document.as_value().get(*section), Some(Value::Null));
        match document.key_span(section) {
            // A section whose keys are all commented out, which `set_path`
            // cannot fill. The key goes on the line below the section's name,
            // and a spelled out `null` then fails to parse, changing nothing.
            Some((_, end)) if empty => {
                let source = document.source();
                let next = source[end..].find('\n').map(|offset| end + offset + 1);
                let at = next.unwrap_or(source.len());
                let separator = if next.is_some() { "" } else { newline };
                // Lined up with the comments of the section, when it has some.
                let indent = source[at..]
                    .lines()
                    .map(|line| (line, line.trim_start()))
                    .take_while(|(_, text)| text.is_empty() || text.starts_with('#'))
                    .find_map(|(line, text)| {
                        let width = line.len() - text.len();
                        (width > 0 && !text.is_empty()).then(|| &line[..width])
                    })
                    .unwrap_or("  ");
                let value = noyalib::to_string(value)?;
                let line = format!("{separator}{indent}{key}: {}{newline}", value.trim_end());
                document.replace_span(at, at, &line)?;
            }
            _ => document.set_path(&format!("{section}.{key}"), value)?,
        }
    }
    Ok(document.to_string())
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
    use crate::state::{Choice, ScalingMode};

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

    fn video(wallpaper: &str) -> Settings {
        Settings {
            all: Choice {
                wallpaper: Some(wallpaper.into()),
                scaling: ScalingMode::Fit,
                fps: Some(24),
            },
            ..Settings::default()
        }
    }

    /// `all` everywhere, except `own` on each of its monitors.
    fn with_monitors(all: Option<&str>, own: &[(&str, &str)]) -> Settings {
        let choice = |wallpaper: &str| Choice {
            wallpaper: Some(wallpaper.into()),
            ..Choice::default()
        };
        Settings {
            all: all.map(choice).unwrap_or_default(),
            monitors: own
                .iter()
                .map(|(name, wallpaper)| ((*name).to_owned(), choice(wallpaper)))
                .collect(),
            ..Settings::default()
        }
    }

    /// The file after saving `settings` over `content`.
    fn saved(content: Option<&str>, settings: &Settings) -> (Result<()>, Option<String>) {
        saved_with(content, settings, &[])
    }

    fn saved_with(
        content: Option<&str>,
        settings: &Settings,
        connected: &[&str],
    ) -> (Result<()>, Option<String>) {
        let connected: Vec<_> = connected.iter().map(|&name| name.to_owned()).collect();
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("wallr/config.yaml");
        if let Some(content) = content {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, content).unwrap();
        }
        let result = save(Some(settings), &connected, &[], &|name| {
            (name == "XDG_CONFIG_HOME").then(|| dir.path().into())
        });
        (result, std::fs::read_to_string(&path).ok())
    }

    /// What wallr would read back.
    fn values(content: &str) -> (Option<String>, Option<String>, Option<u64>) {
        let value: Value = noyalib::from_str(content).unwrap();
        let text = |key: &str| value["wallpaper"][key].as_str().map(str::to_owned);
        (
            text("default"),
            text("mode"),
            value["daemon"]["max_fps"].as_u64(),
        )
    }

    #[rstest]
    #[case::no_file(None)]
    #[case::empty(Some(""))]
    #[case::comments_only(Some("# mine\n"))]
    #[case::other_sections(Some("reload:\n  - pkill -USR1 kitty\n"))]
    #[case::empty_sections(Some("wallpaper:\ndaemon:\n"))]
    #[case::commented_out_section(Some(
        "wallpaper:\n  # default: a.png\ndaemon:\n  socket: /tmp/s\n"
    ))]
    #[case::existing_values(Some(
        "wallpaper:\n  default: ~/a.png\n  mode: tile\ndaemon:\n  max_fps: 60\n"
    ))]
    #[case::section_without_a_newline(Some("wallpaper:"))]
    #[case::null_value(Some("wallpaper:\n  default: null\ndaemon:\n  max_fps:\n"))]
    fn saved_settings_are_read_back(#[case] content: Option<&str>) {
        let (result, file) = saved(content, &video("/walls/a #1: b.mp4"));

        result.unwrap();
        assert_eq!(
            values(&file.unwrap()),
            (
                Some("/walls/a #1: b.mp4".into()),
                Some("fit".into()),
                Some(24)
            )
        );
    }

    #[test]
    fn everything_else_is_kept_as_written() {
        let content = "# my setup\nwallpaper:\n  default: a.png # the old one\n  mute: true\n  monitors:\n    - name: DP-1\n      file: b.png\n\nhooks:\n  after: [\"notify-send done\"]\n";

        let (result, file) = saved(Some(content), &video("/walls/c.png"));

        result.unwrap();
        let file = file.unwrap();
        for kept in [
            "# my setup\n",
            "# the old one",
            "  mute: true\n",
            "    - name: DP-1\n      file: b.png\n",
            "\nhooks:\n  after: [\"notify-send done\"]\n",
        ] {
            assert!(file.contains(kept), "{kept:?} is missing from:\n{file}");
        }
    }

    #[rstest]
    #[case::spacing_and_comments(
        "# top\n\nwallpaper:\n    # about\n    default:    a.png   # trailing\n\n    mode: tile\n\ndaemon:\n    max_fps: 60 # cap\n",
        "# top\n\nwallpaper:\n    # about\n    default:    /w.mp4   # trailing\n\n    mode: fit\n\ndaemon:\n    max_fps: 24 # cap\n"
    )]
    #[case::quotes(
        "wallpaper:\n  default: \"a.png\"\n  mode: 'tile'\ndaemon:\n  max_fps: 60\n",
        "wallpaper:\n  default: \"/w.mp4\"\n  mode: 'fit'\ndaemon:\n  max_fps: 24\n"
    )]
    #[case::empty_section_with_comments(
        "wallpaper:\n    # mode: tile\ndaemon:\n    max_fps: 60\n",
        "wallpaper:\n    default: /w.mp4\n    mode: fit\n    # mode: tile\ndaemon:\n    max_fps: 24\n"
    )]
    #[case::windows_line_endings(
        "wallpaper:\r\ndaemon:\r\n  socket: /s\r\n",
        "wallpaper:\r\n  default: /w.mp4\r\n  mode: fit\r\ndaemon:\r\n  socket: /s\r\n  max_fps: 24\r\n"
    )]
    fn only_the_saved_values_change(#[case] content: &str, #[case] expected: &str) {
        let (result, file) = saved(Some(content), &video("/w.mp4"));

        result.unwrap();
        assert_eq!(file.as_deref(), Some(expected));
    }

    /// The `file` of each monitor, as wallr would read it.
    fn files(content: &str) -> Vec<(String, Option<String>)> {
        let value: Value = noyalib::from_str(content).unwrap();
        let text = |entry: &Value, key| entry.get(key).and_then(Value::as_str).map(str::to_owned);
        value["wallpaper"]["monitors"]
            .as_sequence()
            .unwrap()
            .iter()
            .map(|entry| (text(entry, "name").unwrap(), text(entry, "file")))
            .collect()
    }

    fn file(name: &str, file: Option<&str>) -> (String, Option<String>) {
        (name.to_owned(), file.map(str::to_owned))
    }

    #[rstest]
    #[case::no_file(None)]
    #[case::no_list(Some("wallpaper:\n  mode: tile\n"))]
    #[case::empty_list(Some("wallpaper:\n  monitors: []\n"))]
    #[case::null_list(Some("wallpaper:\n  monitors:\n  mode: tile\n"))]
    #[case::commented_out_section(Some("wallpaper:\n  # mode: tile\n"))]
    #[case::listed_without_a_file(Some("wallpaper:\n  monitors:\n    - name: DP-2\n"))]
    #[case::listed_with_a_file(Some("wallpaper:\n  monitors: [{name: DP-2, file: old.png}]\n"))]
    fn the_wallpaper_of_one_monitor_is_saved(
        #[case] content: Option<&str>,
        #[values(None, Some("/walls/a.png"))] all: Option<&str>,
    ) {
        let settings = with_monitors(all, &[("DP-2", "/walls/b #2.png")]);

        let (result, written) = saved_with(content, &settings, &["DP-2"]);

        result.unwrap();
        assert_eq!(
            files(&written.unwrap()),
            [file("DP-2", Some("/walls/b #2.png"))]
        );
    }

    #[test]
    fn a_wallpaper_for_all_replaces_the_files_of_connected_monitors_only() {
        let content = "wallpaper:\n  monitors:\n    - name: DP-1\n      file: a.png\n    # the projector\n    - name: HDMI-A-1\n      file: b.png # keep\n";

        let (result, written) = saved_with(
            Some(content),
            &with_monitors(Some("/c.png"), &[]),
            &["DP-1", "DP-2"],
        );

        result.unwrap();
        let written = written.unwrap();
        assert_eq!(
            files(&written),
            [file("DP-1", None), file("HDMI-A-1", Some("b.png"))]
        );
        assert!(written.contains("# the projector"), "{written}");
        assert!(written.contains("file: b.png # keep"), "{written}");
    }

    #[test]
    fn without_a_wallpaper_for_all_the_other_monitors_are_left_alone() {
        let content = "wallpaper:\n  default: a.png\n  mode: tile\n  monitors:\n    - name: DP-1\n      file: b.png\n";

        let (result, written) = saved_with(
            Some(content),
            &with_monitors(None, &[("DP-2", "/c.png")]),
            &["DP-1", "DP-2"],
        );

        result.unwrap();
        let written = written.unwrap();
        assert_eq!(
            files(&written),
            [file("DP-1", Some("b.png")), file("DP-2", Some("/c.png"))]
        );
        assert!(written.starts_with("wallpaper:\n  default: a.png\n  mode: tile\n"));
    }

    #[test]
    fn a_path_of_one_monitor_that_wallr_would_expand_is_refused() {
        let (result, written) = saved(
            None,
            &with_monitors(Some("/a.png"), &[("DP-1", "/$HOME.png")]),
        );

        assert!(matches!(result, Err(Error::UnsavableWallpaper { .. })));
        assert_eq!(written, None);
    }

    #[test]
    fn an_image_leaves_the_frame_rate_limit_alone() {
        let (result, file) = saved(Some("daemon:\n  max_fps: 60\n"), &video("/walls/a.png"));

        result.unwrap();
        assert_eq!(values(&file.unwrap()).2, Some(60));
    }

    #[test]
    fn a_section_spelled_as_null_is_reported_and_left_alone() {
        let (result, file) = saved(Some("wallpaper: null\n"), &video("/a.png"));

        assert!(matches!(result, Err(Error::ConfigNotEditable { .. })));
        assert_eq!(file.as_deref(), Some("wallpaper: null\n"));
    }

    #[test]
    fn an_invalid_file_is_not_touched() {
        let (result, file) = saved(Some("daemon: [unclosed\n"), &video("/a.png"));

        assert!(matches!(result, Err(Error::InvalidConfig { .. })));
        assert_eq!(file.as_deref(), Some("daemon: [unclosed\n"));
    }

    #[rstest]
    #[case::variable("/walls/$HOME.png")]
    #[case::braced("/walls/${x}.png")]
    fn a_path_wallr_would_expand_is_refused(#[case] wallpaper: &str) {
        let (result, file) = saved(None, &video(wallpaper));

        assert!(matches!(result, Err(Error::UnsavableWallpaper { .. })));
        assert_eq!(file, None);
    }

    #[test]
    fn a_dollar_that_wallr_keeps_is_saved() {
        let (result, _) = saved(None, &video("/walls/100$.png"));

        result.unwrap();
    }

    #[test]
    fn a_path_that_is_not_utf8_is_refused() {
        use std::os::unix::ffi::OsStringExt;
        let mut settings = video("/a.png");
        settings.all.wallpaper = Some(OsString::from_vec(b"/walls/\xff.png".to_vec()).into());

        let (result, file) = saved(None, &settings);

        assert!(matches!(result, Err(Error::UnsavableWallpaper { .. })));
        assert_eq!(file, None);
    }

    #[test]
    fn saving_without_a_wallpaper_writes_nothing() {
        let (result, file) = saved(None, &Settings::default());

        result.unwrap();
        assert_eq!(file, None);
    }

    #[test]
    fn saving_without_a_home_is_reported() {
        let result = save(Some(&video("/a.png")), &[], &[], &|_| None);

        assert!(matches!(result, Err(Error::NoConfigPath)));
    }

    #[test]
    fn a_file_that_cannot_be_replaced_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        // The longest file name leaves no room for the temporary one, even for
        // root, which ignores permissions.
        let path = dir.path().join("c".repeat(255));

        let result = save(Some(&video("/a.png")), &[], &[], &|name| {
            (name == "WALLR_CONFIG").then(|| path.clone().into())
        });

        assert!(matches!(result, Err(Error::ConfigNotSaved { .. })));
    }

    #[test]
    fn a_failed_write_is_reported() {
        let dir = tempfile::tempdir().unwrap();
        // A folder below a file cannot be created.
        let file = dir.path().join("file");
        std::fs::write(&file, "").unwrap();

        let result = save(Some(&video("/a.png")), &[], &[], &|name| {
            (name == "WALLR_CONFIG").then(|| file.join("config.yaml").into())
        });

        assert!(matches!(
            result,
            Err(Error::Io { .. } | Error::ConfigNotSaved { .. })
        ));
    }

    fn save_effects(content: &str, effects: &[(ImageEffect, f64)]) -> (String, Values) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("config.yaml");
        std::fs::write(&path, content).unwrap();
        let var = |name: &str| (name == "WALLR_CONFIG").then(|| path.clone().into());
        save(None, &[], effects, &var).unwrap();
        let read = image_effects(&var).unwrap();
        (std::fs::read_to_string(&path).unwrap(), read)
    }

    #[rstest]
    #[case::empty("")]
    #[case::no_section("wallpaper:\n  mode: tile\n")]
    #[case::empty_section("effects:\n")]
    #[case::existing("effects:\n  blur: 1\n  brightness: 0\n")]
    fn saved_effects_are_read_back(#[case] content: &str) {
        let changes = [(ImageEffect::Blur, 4.5), (ImageEffect::Brightness, -0.2)];

        let (_, read) = save_effects(content, &changes);

        assert_eq!(read.get(ImageEffect::Blur), 4.5);
        assert_eq!(read.get(ImageEffect::Brightness), -0.2);
        assert_eq!(read.get(ImageEffect::Contrast), 1.0);
    }

    #[test]
    fn saving_effects_leaves_the_rest_of_the_file_alone() {
        let content = "# mine\nwallpaper:\n  default: a.png\neffects:\n  sepia: 1 # old look\n";

        let (file, _) = save_effects(content, &[(ImageEffect::Sepia, 0.5)]);

        assert_eq!(file, content.replace("sepia: 1 ", "sepia: 0.5 "));
    }

    #[test]
    fn only_shader_files_wallr_accepts_are_custom_transitions() {
        let dir = tempfile::tempdir().unwrap();
        let effects = dir.path().join("wallr/effects");
        std::fs::create_dir_all(&effects).unwrap();
        for file in [
            "zoom-in.wgsl",
            "aurora.wgsl",
            "Bad.wgsl",
            "fade.wgsl",
            "a.txt",
        ] {
            std::fs::write(effects.join(file), "").unwrap();
        }

        let names =
            custom_transitions(&|name| (name == "XDG_CONFIG_HOME").then(|| dir.path().into()));

        assert_eq!(names, ["aurora", "zoom-in"]);
    }
}
