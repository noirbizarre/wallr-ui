//! The binary as a user starts it, without a screen to draw on.

use assert_cmd::Command;
use predicates::str::contains;
use rstest::rstest;

/// The binary, cut off from any display or session of whoever runs the tests.
fn wallr_ui(home: &std::path::Path) -> Command {
    let mut command = Command::new(env!("CARGO_BIN_EXE_wallr-ui"));
    command
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("DISPLAY")
        .env_remove("GDK_BACKEND")
        .env("XDG_RUNTIME_DIR", home)
        .env("HOME", home)
        .env("DBUS_SESSION_BUS_ADDRESS", "disabled:")
        .timeout(std::time::Duration::from_secs(20));
    command
}

#[rstest]
#[case::version("--version", concat!("wallr-ui ", env!("CARGO_PKG_VERSION")))]
#[case::help("--help", "--verbose")]
fn information_is_printed_without_a_display(#[case] argument: &str, #[case] expected: &str) {
    let home = tempfile::tempdir().unwrap();

    wallr_ui(home.path())
        .arg(argument)
        .assert()
        .success()
        .stdout(contains(expected));
}

#[test]
fn an_unknown_argument_is_refused() {
    let home = tempfile::tempdir().unwrap();

    wallr_ui(home.path()).arg("--nope").assert().code(2);
}

#[rstest]
#[case::quiet(&[])]
#[case::verbose(&["--verbose"])]
fn starting_without_a_display_fails(#[case] arguments: &[&str]) {
    let home = tempfile::tempdir().unwrap();

    wallr_ui(home.path()).args(arguments).assert().failure();
}
