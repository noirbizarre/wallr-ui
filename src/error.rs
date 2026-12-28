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
    #[expect(dead_code, reason = "raised when saving the configuration, issue #8")]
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

    /// The socket cannot be located.
    #[error("XDG_RUNTIME_DIR is not set, so the wallr socket cannot be located")]
    #[diagnostic(
        code(wallr_ui::wallr::no_runtime_dir),
        help("Start wallr-ui from your desktop session, or set XDG_RUNTIME_DIR.")
    )]
    NoRuntimeDir,
}
