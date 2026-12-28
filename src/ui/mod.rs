//! The GTK4 and libadwaita user interface.
//!
//! Views render [`crate::state::AppState`] from the [`store::Store`] and never
//! open sockets or files themselves.

mod actions;
mod connection;
mod effects;
mod library;
mod monitors;
mod preferences;
mod preview;
mod previewer;
mod scanner;
mod settings;
mod store;
mod thumbnails;
mod transition;
mod window;

use adw::prelude::*;
use miette::Diagnostic;

use crate::error::Error;
use crate::i18n::trf;
use crate::state::Problem;

/// The application identifier, also used as the Wayland `app_id`.
pub(crate) const APP_ID: &str = "io.github.noirbizarre.WallrUi";

/// Present the main window, creating it on first activation.
pub(crate) fn activate(app: &adw::Application) {
    if let Some(window) = app.active_window() {
        window.present();
        return;
    }

    window::build(app).present();
}

/// Flatten an error into what a view can show: what failed and what to do.
fn problem(error: &Error) -> Problem {
    let reason = match std::error::Error::source(error) {
        Some(source) => trf(
            "{error}: {cause}",
            &[
                ("error", &error.to_string()),
                ("cause", &source.to_string()),
            ],
        ),
        None => error.to_string(),
    };
    let help = error
        .help()
        .map(|help| help.to_string())
        .unwrap_or_default();
    Problem { reason, help }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_application_id_is_valid() {
        assert!(adw::gio::Application::id_is_valid(APP_ID));
    }

    #[test]
    fn a_problem_says_what_failed_and_what_to_do() {
        let flat = problem(&Error::DaemonUnavailable {
            path: "/run/wallr.sock".into(),
            source: std::io::ErrorKind::NotFound.into(),
        });

        assert!(flat.reason.contains("/run/wallr.sock"));
        assert!(flat.reason.contains(": entity not found"));
        assert!(!flat.help.is_empty());
    }
}
