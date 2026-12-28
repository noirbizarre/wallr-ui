//! The error type, and the diagnostics it renders to.
//!
//! `thiserror` defines them, `miette` renders them. A diagnostic must carry the
//! two things the user does not already know: what specifically failed, and
//! what to do about it.

use miette::Diagnostic;
use thiserror::Error;

use crate::i18n::{tr, trf};

/// The crate's result type.
pub(crate) type Result<T> = std::result::Result<T, Error>;

/// Everything that can go wrong.
///
/// Diagnostic codes are `wallr_ui::<module>::<kind>`. A code is a public
/// identifier users grep for, so renaming one is a breaking change.
#[derive(Debug, Error, Diagnostic)]
#[non_exhaustive]
pub(crate) enum Error {
    /// Reading or writing a file failed.
    #[error(
        "{}",
        trf("failed to access `{path}`", &[("path", &.path.to_string())])
    )]
    #[diagnostic(code(wallr_ui::error::io))]
    Io {
        /// The path that could not be accessed.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// Nothing accepted a connection on the daemon socket.
    #[error(
        "{}",
        trf("cannot reach the wallr daemon at `{path}`", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::unavailable),
        help("{}", tr("Start it with `wallr daemon`, then retry."))
    )]
    DaemonUnavailable {
        /// The socket that was tried.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// No daemon socket, and no `wallr` command to start a daemon with.
    #[error(
        "{}",
        trf("cannot reach the wallr daemon at `{path}`, and there is no `wallr` command in PATH", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::not_installed),
        help(
            "{}",
            tr("Install wallr, or if it is installed elsewhere, run `wallr daemon` from there.")
        )
    )]
    NotInstalled {
        /// The socket that was tried.
        path: String,
    },

    /// The file holding wallr-ui's preferences is not valid.
    #[error(
        "{}",
        trf("cannot read the preferences `{path}`", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::preferences::invalid),
        help(
            "{}",
            tr("Fix or delete the file, then restart wallr-ui. It is not changed until then.")
        )
    )]
    InvalidPreferences {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: serde_json::Error,
    },

    /// The preferences could not be written.
    #[error(
        "{}",
        trf("cannot save the preferences `{path}`", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::preferences::not_saved),
        help(
            "{}",
            tr("Check that you can write to this file and that the disk is not full.")
        )
    )]
    PreferencesNotSaved {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// wallr's configuration file is not valid YAML, or `daemon.socket` is
    /// not a string.
    #[error(
        "{}",
        trf("cannot read the wallr configuration `{path}`", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::config::invalid),
        help("{}", tr("Fix the YAML in the file, then retry."))
    )]
    InvalidConfig {
        /// The configuration file.
        path: String,
        /// Why.
        #[source]
        source: noyalib::Error,
    },

    /// The configuration file is valid, but its layout cannot be changed
    /// without rewriting what the user wrote.
    #[error(
        "{}",
        trf("cannot change the wallr configuration `{path}` without rewriting it", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::config::not_editable),
        help(
            "{}",
            tr("Write the `wallpaper` and `daemon` sections as indented keys, then retry.")
        )
    )]
    ConfigNotEditable {
        /// The configuration file.
        path: String,
        /// Why.
        #[source]
        source: noyalib::Error,
    },

    /// The configuration file could not be written.
    #[error(
        "{}",
        trf("cannot save the wallr configuration `{path}`", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::config::not_saved),
        help(
            "{}",
            tr("Check that you can write to this file and that the disk is not full.")
        )
    )]
    ConfigNotSaved {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// A wallpaper path that wallr would not read back as written.
    #[error(
        "{}",
        trf("the wallpaper path `{path}` cannot be written to wallr's configuration", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::config::unsavable_wallpaper),
        help(
            "{}",
            tr("Rename the file or its folder, without `$` and as valid UTF-8.")
        )
    )]
    UnsavableWallpaper {
        /// The path.
        path: String,
    },

    /// There is nowhere to find wallr's configuration.
    #[error(
        "{}",
        tr(
            "neither WALLR_CONFIG, XDG_CONFIG_HOME nor HOME is set, so there is no file to save to"
        )
    )]
    #[diagnostic(
        code(wallr_ui::config::no_path),
        help("{}", tr("Start wallr-ui from your desktop session, or set HOME."))
    )]
    NoConfigPath,

    /// The configured socket path refers to a variable that is not set.
    #[error(
        "{}",
        trf("the wallr socket path uses ${name}, which is not set", &[("name", &.name.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::unset_variable),
        help(
            "{}",
            tr("Set it for wallr-ui, or change `daemon.socket` in wallr's configuration.")
        )
    )]
    UnsetVariable {
        /// The variable.
        name: String,
    },

    /// The configured socket path cannot be expanded.
    #[error(
        "{}",
        trf("the wallr socket path `{path}` has a malformed `${...}` reference", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::invalid_socket),
        help(
            "{}",
            tr("Fix `daemon.socket` in wallr's configuration, or `WALLR_SOCKET`.")
        )
    )]
    InvalidSocket {
        /// The path as configured.
        path: String,
    },

    /// The daemon did not answer in time.
    #[error(
        "{}",
        trf("the wallr daemon did not answer `{command}` in time", &[("command", .command)])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::timeout),
        help(
            "{}",
            tr("It may be busy loading a wallpaper. Restart it if this persists.")
        )
    )]
    Timeout {
        /// The command that was sent.
        command: &'static str,
    },

    /// The connection broke before a full answer arrived.
    #[error(
        "{}",
        trf("the connection to the wallr daemon closed during `{command}`", &[("command", .command)])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::connection_lost),
        help("{}", tr("Check that `wallr daemon` is still running."))
    )]
    ConnectionLost {
        /// The command that was sent.
        command: &'static str,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// The answer does not have the expected form.
    #[error(
        "{}",
        trf("cannot read the answer to `{command}`: {detail}", &[("command", .command), ("detail", &.detail.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::unreadable_response),
        help(
            "{}",
            tr("This wallr version may word its answers differently. Report the problem.")
        )
    )]
    UnreadableResponse {
        /// The command that was sent.
        command: &'static str,
        /// What was wrong.
        detail: String,
    },

    /// wallr refused the command.
    #[error(
        "{}",
        trf("wallr rejected `{command}`: {message}", &[("command", .command), ("message", &.message.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::rejected),
        help("{}", tr("Correct what wallr reports, then retry."))
    )]
    Rejected {
        /// The command that was sent.
        command: &'static str,
        /// wallr's own words.
        message: String,
    },

    /// The daemon does not know the command.
    #[error(
        "{}",
        trf("this wallr daemon does not support `{command}`", &[("command", .command)])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::unsupported_command),
        help("{}", tr("Upgrade wallr, then restart its daemon."))
    )]
    UnsupportedCommand {
        /// The command that was sent.
        command: &'static str,
    },

    /// The daemon is older than the oldest supported release.
    #[error(
        "{}",
        trf("wallr {version} is older than {minimum}, the oldest version wallr-ui supports", &[("version", &.version.to_string()), ("minimum", &.minimum.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::unsupported_version),
        help("{}", tr("Upgrade wallr, then restart its daemon."))
    )]
    UnsupportedVersion {
        /// The daemon's version.
        version: crate::state::Version,
        /// The oldest supported version.
        minimum: crate::state::Version,
    },

    /// A wallpaper path that cannot be sent over the socket.
    #[error(
        "{}",
        trf("the wallpaper path `{path}` is not valid UTF-8", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::wallr::unsendable_path),
        help("{}", tr("Rename the file or its folder."))
    )]
    UnsendablePath {
        /// The path, with the invalid bytes replaced.
        path: String,
    },

    /// A library folder cannot be listed.
    #[error(
        "{}",
        trf("cannot read the folder `{path}`", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::library::unreadable_folder),
        help(
            "{}",
            tr("Check that it exists and that you can read it, or remove it from the library.")
        )
    )]
    UnreadableFolder {
        /// The folder.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// A wallpaper cannot be decoded.
    #[error(
        "{}",
        trf("cannot read the image `{path}`", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::library::unreadable_image),
        help(
            "{}",
            tr("Check that the file is a complete PNG, JPEG, WebP or GIF image.")
        )
    )]
    UnreadableImage {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: image::ImageError,
    },

    /// The file holding folders and favourites is not valid.
    #[error(
        "{}",
        trf("cannot read the library settings `{path}`", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::library::invalid_settings),
        help(
            "{}",
            tr("Fix or delete the file, then restart wallr-ui. It is not changed until then.")
        )
    )]
    InvalidLibrary {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: serde_json::Error,
    },

    /// Folders or favourites could not be written.
    #[error(
        "{}",
        trf("cannot save the library settings `{path}`", &[("path", &.path.to_string())])
    )]
    #[diagnostic(
        code(wallr_ui::library::not_saved),
        help(
            "{}",
            tr("Check that you can write to this file and that the disk is not full.")
        )
    )]
    LibraryNotSaved {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// There is nowhere to keep the library settings.
    #[error(
        "{}",
        tr("neither XDG_CONFIG_HOME nor HOME is set, so wallr-ui cannot save its own files")
    )]
    #[diagnostic(
        code(wallr_ui::library::no_config_dir),
        help("{}", tr("Start wallr-ui from your desktop session, or set HOME."))
    )]
    NoConfigDir,

    /// The socket cannot be located.
    #[error(
        "{}",
        tr("XDG_RUNTIME_DIR is not set, so the wallr socket cannot be located")
    )]
    #[diagnostic(
        code(wallr_ui::wallr::no_runtime_dir),
        help(
            "{}",
            tr("Start wallr-ui from your desktop session, or set XDG_RUNTIME_DIR.")
        )
    )]
    NoRuntimeDir,
}
