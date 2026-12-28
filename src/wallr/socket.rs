//! Finds the daemon socket the way wallr does.

use std::ffi::OsString;
use std::path::PathBuf;

use crate::error::{Error, Result};

const DEFAULT: &str = "$XDG_RUNTIME_DIR/wallr.sock";

/// `WALLR_SOCKET` wins over the configured path, which wins over the default.
pub(super) fn path(
    var: &dyn Fn(&str) -> Option<OsString>,
    configured: Option<String>,
) -> Result<PathBuf> {
    let template = var("WALLR_SOCKET")
        .filter(|value| !value.is_empty())
        .and_then(|value| value.into_string().ok())
        .or(configured)
        .unwrap_or_else(|| DEFAULT.to_owned());
    expand(var, &template)
}

/// Expand a leading `~`, `$VAR` and `${VAR}`, like wallr's `expand_path`.
fn expand(var: &dyn Fn(&str) -> Option<OsString>, template: &str) -> Result<PathBuf> {
    let lookup = |name: &str| {
        var(name)
            // An empty value would silently move the socket to another folder.
            .filter(|value| !value.is_empty())
            .and_then(|value| value.into_string().ok())
            .ok_or_else(|| match name {
                "XDG_RUNTIME_DIR" => Error::NoRuntimeDir,
                _ => Error::UnsetVariable { name: name.into() },
            })
    };
    let malformed = || Error::InvalidSocket {
        path: template.into(),
    };
    let is_name = |c: char| c.is_ascii_alphanumeric() || c == '_';

    let mut expanded = String::new();
    let mut rest = template;
    if rest == "~" || rest.starts_with("~/") {
        expanded = lookup("HOME")?;
        rest = &rest[1..];
    }
    while let Some((before, after)) = rest.split_once('$') {
        expanded.push_str(before);
        if let Some(braced) = after.strip_prefix('{') {
            let (name, tail) = braced.split_once('}').ok_or_else(malformed)?;
            if name.is_empty() || !name.chars().all(is_name) {
                return Err(malformed());
            }
            expanded.push_str(&lookup(name)?);
            rest = tail;
        } else {
            let end = after.find(|c| !is_name(c)).unwrap_or(after.len());
            let (name, tail) = after.split_at(end);
            // A lone `$` is an ordinary character.
            if name.is_empty() {
                expanded.push('$');
            } else {
                expanded.push_str(&lookup(name)?);
            }
            rest = tail;
        }
    }
    expanded.push_str(rest);
    Ok(expanded.into())
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;

    fn env(name: &str) -> Option<OsString> {
        match name {
            "XDG_RUNTIME_DIR" => Some("/run/user/1".into()),
            "HOME" => Some("/home/u".into()),
            _ => None,
        }
    }

    #[rstest]
    #[case::default(None, "/run/user/1/wallr.sock")]
    #[case::tilde(Some("~/w.sock"), "/home/u/w.sock")]
    #[case::braced(Some("${HOME}/w.sock"), "/home/u/w.sock")]
    #[case::literal_dollar(Some("/tmp/$/w$"), "/tmp/$/w$")]
    fn the_path_is_expanded_like_wallr_does(
        #[case] configured: Option<&str>,
        #[case] expected: &str,
    ) {
        let path = path(&env, configured.map(str::to_owned)).unwrap();

        assert_eq!(path, PathBuf::from(expected));
    }

    #[test]
    fn the_environment_overrides_the_configuration() {
        let var = |name: &str| (name == "WALLR_SOCKET").then(|| "/tmp/env.sock".into());

        let path = path(&var, Some("/tmp/file.sock".into())).unwrap();

        assert_eq!(path, PathBuf::from("/tmp/env.sock"));
    }

    #[rstest]
    #[case::unset(None)]
    #[case::empty(Some(OsString::new()))]
    fn a_session_without_a_runtime_directory_is_reported(#[case] dir: Option<OsString>) {
        let result = path(&|_| dir.clone(), None);

        assert!(matches!(result, Err(Error::NoRuntimeDir)));
    }

    #[rstest]
    #[case::unset("$NOPE/w.sock")]
    #[case::unterminated("${HOME/w.sock")]
    #[case::empty_name("${}/w.sock")]
    fn a_path_that_cannot_be_expanded_is_reported(#[case] configured: &str) {
        let result = path(&env, Some(configured.into()));

        assert!(matches!(
            result,
            Err(Error::UnsetVariable { .. } | Error::InvalidSocket { .. })
        ));
    }
}
