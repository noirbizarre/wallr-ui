//! The GTK4 and libadwaita user interface.
//!
//! Views render [`crate::state::AppState`] from the [`store::Store`] and never
//! open sockets or files themselves.

mod connection;
mod library;
mod preview;
mod settings;
mod store;
mod window;

use adw::prelude::*;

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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_application_id_is_valid() {
        assert!(adw::gio::Application::id_is_valid(APP_ID));
    }
}
