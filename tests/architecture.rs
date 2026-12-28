//! The module boundaries described in AGENTS.md.
//!
//! A source scan rather than the type system, because a binary-only crate has
//! no crate boundary that could enforce them.

use std::path::Path;

use rstest::rstest;

const TOOLKIT: &[&str] = &["gtk::", "adw::", "gtk4::", "libadwaita::"];
const SOCKETS: &[&str] = &["UnixStream", "UnixListener", "std::os::unix::net"];
const FILES: &[&str] = &["std::fs", "File::"];
/// Only an explicit Save writes wallr's configuration, never the daemon code.
const SAVING: &[&str] = &["config::save", "files::"];

#[rstest]
#[case::state_is_pure("state", &[TOOLKIT, SOCKETS, FILES])]
#[case::the_integration_has_no_widgets_and_writes_no_files("wallr", &[TOOLKIT, FILES, SAVING])]
#[case::the_configuration_has_no_widgets_and_no_sockets("config", &[TOOLKIT, SOCKETS])]
#[case::the_library_has_no_widgets_and_no_sockets("library", &[TOOLKIT, SOCKETS])]
#[case::the_preferences_have_no_widgets_and_no_sockets("preferences", &[TOOLKIT, SOCKETS])]
#[case::the_views_do_no_input_or_output("ui", &[SOCKETS, FILES])]
fn a_module_respects_its_boundary(#[case] module: &str, #[case] forbidden: &[&[&str]]) {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src")
        .join(module);
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        // A nested directory would fail to read here, which is the reminder to
        // make this walk recursive.
        let source = std::fs::read_to_string(&path).unwrap();
        // Tests may build fixtures with anything.
        let code = source.split("#[cfg(test)]\nmod tests").next().unwrap();
        for needle in forbidden.iter().copied().flatten() {
            assert!(
                !code.contains(needle),
                "{} must not use `{needle}`",
                path.display()
            );
        }
    }
}
