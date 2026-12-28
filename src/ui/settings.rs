//! The settings view. So far it reports the daemon connection; the rest is
//! issue #11.

use adw::glib;
use adw::prelude::*;

use super::store::Store;
use crate::state::{Connection, Playback};

pub(crate) fn build(store: &Store) -> adw::PreferencesPage {
    let daemon = adw::PreferencesGroup::builder()
        .title("wallr daemon")
        .build();
    let status = row(&daemon, "Status");
    let version = row(&daemon, "Version");
    let playback = row(&daemon, "Playback");
    let warning = row(&daemon, "Warning");
    store.subscribe(glib::clone!(
        #[weak]
        status,
        #[weak]
        version,
        #[weak]
        playback,
        #[weak]
        warning,
        move |state| {
            status.set_subtitle(&describe(&state.connection));
            version.set_subtitle(
                &state
                    .daemon
                    .version
                    .map_or_else(|| "Unknown".into(), |version| version.to_string()),
            );
            playback.set_subtitle(match state.daemon.playback {
                Some(Playback::Running) => "Running",
                Some(Playback::Paused) => "Paused",
                None => "Unknown",
            });
            warning.set_subtitle(state.daemon.warning.as_deref().unwrap_or_default());
            warning.set_visible(state.daemon.warning.is_some());
        }
    ));

    let page = adw::PreferencesPage::new();
    page.add(&daemon);
    page
}

fn row(group: &adw::PreferencesGroup, title: &str) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .title(title)
        // Error texts contain paths, which must not be parsed as markup.
        .use_markup(false)
        .subtitle_selectable(true)
        .build();
    group.add(&row);
    row
}

fn describe(connection: &Connection) -> String {
    match connection {
        Connection::Checking => "Checking…".into(),
        Connection::Reachable => "Connected".into(),
        Connection::Incompatible { reason, help } | Connection::Unavailable { reason, help } => {
            format!("{reason}\n{help}")
        }
    }
}
