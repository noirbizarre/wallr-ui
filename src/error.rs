//! The error type, and the diagnostics it renders to.
//!
//! `thiserror` defines them, `miette` renders them. A diagnostic must carry the
//! two things the user does not already know: what specifically failed, and
//! what to do about it.

use miette::Diagnostic;
use thiserror::Error;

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
    #[error("failed to access `{path}`")]
    #[diagnostic(code(wallr_ui::error::io))]
    Io {
        /// The path that could not be accessed.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// Nothing accepted a connection on the daemon socket.
    #[error("cannot reach the wallr daemon at `{path}`")]
    #[diagnostic(
        code(wallr_ui::wallr::unavailable),
        help("Start it with `wallr daemon`, then retry.")
    )]
    DaemonUnavailable {
        /// The socket that was tried.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// wallr's configuration file is not valid YAML, or `daemon.socket` is
    /// not a string.
    #[error("cannot read the wallr configuration `{path}`")]
    #[diagnostic(
        code(wallr_ui::config::invalid),
        help("Fix the file, or run `wallr config validate` to find the problem.")
    )]
    InvalidConfig {
        /// The configuration file.
        path: String,
        /// Why.
        #[source]
        source: noyalib::Error,
    },

    /// The configured socket path refers to a variable that is not set.
    #[error("the wallr socket path uses ${name}, which is not set")]
    #[diagnostic(
        code(wallr_ui::wallr::unset_variable),
        help("Set it for wallr-ui, or change `daemon.socket` in wallr's configuration.")
    )]
    UnsetVariable {
        /// The variable.
        name: String,
    },

    /// The configured socket path cannot be expanded.
    #[error("the wallr socket path `{path}` has a malformed `${{...}}` reference")]
    #[diagnostic(
        code(wallr_ui::wallr::invalid_socket),
        help("Fix `daemon.socket` in wallr's configuration, or `WALLR_SOCKET`.")
    )]
    InvalidSocket {
        /// The path as configured.
        path: String,
    },

    /// The daemon did not answer in time.
    #[error("the wallr daemon did not answer `{command}` in time")]
    #[diagnostic(
        code(wallr_ui::wallr::timeout),
        help("It may be busy loading a wallpaper. Restart it if this persists.")
    )]
    Timeout {
        /// The command that was sent.
        command: &'static str,
    },

    /// The connection broke before a full answer arrived.
    #[error("the connection to the wallr daemon closed during `{command}`")]
    #[diagnostic(
        code(wallr_ui::wallr::connection_lost),
        help("Check that `wallr daemon` is still running.")
    )]
    ConnectionLost {
        /// The command that was sent.
        command: &'static str,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// The answer does not have the expected form.
    #[error("cannot read the answer to `{command}`: {detail}")]
    #[diagnostic(
        code(wallr_ui::wallr::unreadable_response),
        help("This wallr version may word its answers differently. Report the problem.")
    )]
    UnreadableResponse {
        /// The command that was sent.
        command: &'static str,
        /// What was wrong.
        detail: String,
    },

    /// wallr refused the command.
    #[error("wallr rejected `{command}`: {message}")]
    #[diagnostic(
        code(wallr_ui::wallr::rejected),
        help("Correct what wallr reports, then retry.")
    )]
    Rejected {
        /// The command that was sent.
        command: &'static str,
        /// wallr's own words.
        message: String,
    },

    /// The daemon does not know the command.
    #[error("this wallr daemon does not support `{command}`")]
    #[diagnostic(
        code(wallr_ui::wallr::unsupported_command),
        help("Upgrade wallr, then restart its daemon.")
    )]
    UnsupportedCommand {
        /// The command that was sent.
        command: &'static str,
    },

    /// The daemon is older than the oldest supported release.
    #[error("wallr {version} is older than {minimum}, the oldest version wallr-ui supports")]
    #[diagnostic(
        code(wallr_ui::wallr::unsupported_version),
        help("Upgrade wallr, then restart its daemon.")
    )]
    UnsupportedVersion {
        /// The daemon's version.
        version: crate::state::Version,
        /// The oldest supported version.
        minimum: crate::state::Version,
    },

    /// A wallpaper path that cannot be sent over the socket.
    #[error("the wallpaper path `{path}` is not valid UTF-8")]
    #[diagnostic(
        code(wallr_ui::wallr::unsendable_path),
        help("Rename the file or its folder.")
    )]
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "raised by the draft preview, issue #6")
    )]
    UnsendablePath {
        /// The path, with the invalid bytes replaced.
        path: String,
    },

    /// A library folder cannot be listed.
    #[error("cannot read the folder `{path}`")]
    #[diagnostic(
        code(wallr_ui::library::unreadable_folder),
        help("Check that it exists and that you can read it, or remove it from the library.")
    )]
    UnreadableFolder {
        /// The folder.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// A wallpaper cannot be decoded.
    #[error("cannot read the image `{path}`")]
    #[diagnostic(
        code(wallr_ui::library::unreadable_image),
        help("Check that the file is a complete PNG, JPEG, WebP or GIF image.")
    )]
    UnreadableImage {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: image::ImageError,
    },

    /// The file holding folders and favourites is not valid.
    #[error("cannot read the library settings `{path}`")]
    #[diagnostic(
        code(wallr_ui::library::invalid_settings),
        help("Fix or delete the file, then restart wallr-ui. It is not changed until then.")
    )]
    InvalidLibrary {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: serde_json::Error,
    },

    /// Folders or favourites could not be written.
    #[error("cannot save the library settings `{path}`")]
    #[diagnostic(
        code(wallr_ui::library::not_saved),
        help("Check that you can write to this file and that the disk is not full.")
    )]
    LibraryNotSaved {
        /// The file.
        path: String,
        /// Why.
        #[source]
        source: std::io::Error,
    },

    /// There is nowhere to keep the library settings.
    #[error("neither XDG_CONFIG_HOME nor HOME is set, so folders and favourites cannot be saved")]
    #[diagnostic(
        code(wallr_ui::library::no_config_dir),
        help("Start wallr-ui from your desktop session, or set HOME.")
    )]
    NoConfigDir,

    /// The socket cannot be located.
    #[error("XDG_RUNTIME_DIR is not set, so the wallr socket cannot be located")]
    #[diagnostic(
        code(wallr_ui::wallr::no_runtime_dir),
        help("Start wallr-ui from your desktop session, or set XDG_RUNTIME_DIR.")
    )]
    NoRuntimeDir,
}
