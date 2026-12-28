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

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::state::{Report, Version};
    use crate::testing::{Desktop, find};

    fn subtitle(page: &adw::PreferencesPage, title: &str) -> String {
        let row = find(page, |row: &adw::ActionRow| row.title() == title).unwrap();
        row.subtitle().unwrap_or_default().to_string()
    }

    #[test]
    fn the_daemon_rows_follow_the_connection() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let page = build(&store);
        assert_eq!(subtitle(&page, "Status"), "Checking…");
        assert_eq!(subtitle(&page, "Version"), "Unknown");
        assert_eq!(subtitle(&page, "Playback"), "Unknown");

        store.update(|state| {
            state.daemon_answered(Report {
                playback: Playback::Paused,
                warning: Some("matugen failed".into()),
                version: Some(Version {
                    major: 0,
                    minor: 13,
                    patch: 0,
                }),
                monitors: None,
            });
        });

        assert_eq!(subtitle(&page, "Status"), "Connected");
        assert_eq!(subtitle(&page, "Version"), "0.13.0");
        assert_eq!(subtitle(&page, "Playback"), "Paused");
        assert_eq!(subtitle(&page, "Warning"), "matugen failed");

        store.update(|state| state.daemon_lost("no socket".into(), "start wallr".into()));

        assert_eq!(subtitle(&page, "Status"), "no socket\nstart wallr");
        let warning = find(&page, |row: &adw::ActionRow| row.title() == "Warning").unwrap();
        assert!(!warning.get_visible());
    }
}
