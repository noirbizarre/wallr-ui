//! The settings view: the wallr daemon, and wallr-ui's own preferences.

use adw::prelude::*;
use adw::{glib, gtk};

use super::connection::Poller;
use super::preferences::Keeper;
use super::store::Store;
use crate::i18n::{noop, tr, trf};
use crate::state::{
    AppState, CUSTOM_TRANSITIONS_SINCE, ColorScheme, Connection, MINIMUM_VERSION, Playback, Version,
};

/// In the order of the color scheme list.
const SCHEMES: [(ColorScheme, &str); 3] = [
    (ColorScheme::System, noop("Follow the system")),
    (ColorScheme::Light, noop("Light")),
    (ColorScheme::Dark, noop("Dark")),
];

pub(super) fn build(store: &Store, poller: &Poller, keeper: &Keeper) -> adw::PreferencesPage {
    let page = adw::PreferencesPage::new();
    page.add(&daemon(store, poller));
    page.add(&application(store, keeper));
    page
}

fn daemon(store: &Store, poller: &Poller) -> adw::PreferencesGroup {
    let check = gtk::Button::builder()
        .label(tr("Check again"))
        .valign(gtk::Align::Center)
        .build();
    check.connect_clicked(glib::clone!(
        #[strong]
        poller,
        move |_| poller.retry()
    ));
    let group = adw::PreferencesGroup::builder()
        .title(tr("wallr daemon"))
        .header_suffix(&check)
        .build();
    let status = row(&group, tr("Status"));
    let socket = row(&group, tr("Socket"));
    let version = row(&group, tr("Version"));
    let supported = row(&group, tr("Supported version"));
    let custom = row(&group, tr("Custom transitions"));
    let playback = row(&group, tr("Playback"));
    let warning = row(&group, tr("Warning"));
    let failure = row(&group, tr("Last connection problem"));
    store.subscribe(glib::clone!(
        #[weak]
        status,
        #[weak]
        socket,
        #[weak]
        version,
        #[weak]
        supported,
        #[weak]
        custom,
        #[weak]
        playback,
        #[weak]
        warning,
        #[weak]
        failure,
        move |state| {
            status.set_subtitle(&describe(&state.connection));
            socket.set_subtitle(
                &state
                    .socket
                    .as_ref()
                    .map_or_else(|| tr("Unknown").into(), |path| path.display().to_string()),
            );
            version.set_subtitle(
                &state
                    .daemon
                    .version
                    .map_or_else(|| tr("Unknown").into(), |version| version.to_string()),
            );
            supported.set_subtitle(&feature(state.daemon.version, MINIMUM_VERSION));
            custom.set_subtitle(&feature(state.daemon.version, CUSTOM_TRANSITIONS_SINCE));
            playback.set_subtitle(match state.daemon.playback {
                Some(Playback::Running) => tr("Running"),
                Some(Playback::Paused) => tr("Paused"),
                None => tr("Unknown"),
            });
            warning.set_subtitle(state.daemon.warning.as_deref().unwrap_or_default());
            warning.set_visible(state.daemon.warning.is_some());
            let past = past_failure(state);
            failure.set_subtitle(past.as_deref().unwrap_or_default());
            failure.set_visible(past.is_some());
        }
    ));
    group
}

fn application(store: &Store, keeper: &Keeper) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title("wallr-ui")
        .description(tr("These preferences do not change wallr's configuration."))
        .build();
    let labels: Vec<_> = SCHEMES.iter().map(|&(_, label)| tr(label)).collect();
    let scheme = adw::ComboRow::builder()
        .title(tr("Color scheme"))
        .model(&gtk::StringList::new(&labels))
        .build();
    scheme.connect_selected_notify(glib::clone!(
        #[strong]
        keeper,
        move |row| {
            if let Some(&(scheme, _)) = SCHEMES.get(row.selected() as usize) {
                keeper.change(|preferences| preferences.color_scheme = scheme);
            }
        }
    ));
    let preview = adw::SwitchRow::builder()
        .title(tr("Preview wallpapers when selected"))
        .subtitle(tr(
            "Each preview runs your wallr hooks and reload commands, and is added to wallr's \
             history. When off, the monitors change on Apply or Play transition only.",
        ))
        .active(true)
        .build();
    preview.connect_active_notify(glib::clone!(
        #[strong]
        keeper,
        move |row| {
            let active = row.is_active();
            keeper.change(|preferences| preferences.preview_on_select = active);
        }
    ));
    group.add(&scheme);
    group.add(&preview);
    let problem = row(&group, tr("Preferences are not saved"));
    store.subscribe(glib::clone!(
        #[weak]
        scheme,
        #[weak]
        preview,
        #[weak]
        problem,
        move |state| {
            // A change made before the file is read would be overwritten.
            scheme.set_sensitive(state.preferences_loaded);
            preview.set_sensitive(state.preferences_loaded);
            let chosen = state.preferences.color_scheme;
            if let Some(index) = SCHEMES.iter().position(|&(scheme, _)| scheme == chosen) {
                scheme.set_selected(index as u32);
            }
            preview.set_active(state.preferences.preview_on_select);
            let failed = state.preferences_problem.as_ref();
            if let Some(failed) = failed {
                problem.set_subtitle(&format!("{}\n{}", failed.reason, failed.help));
            }
            problem.set_visible(failed.is_some());
        }
    ));
    group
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
        Connection::Checking => tr("Checking…").into(),
        Connection::Reachable => tr("Connected").into(),
        Connection::Incompatible { reason, help } | Connection::Unavailable { reason, help } => {
            format!("{reason}\n{help}")
        }
    }
}

/// wallr cannot list what it supports, so this follows from its version.
fn feature(version: Option<Version>, since: Version) -> String {
    match version {
        None => tr("Unknown").into(),
        Some(version) if version >= since => tr("Yes").into(),
        Some(_) => trf(
            "No, this needs wallr {version} or newer",
            &[("version", &since.to_string())],
        ),
    }
}

/// An ongoing problem is already the status.
fn past_failure(state: &AppState) -> Option<String> {
    let failure = state.last_failure.as_ref().filter(|f| !f.ongoing)?;
    let seconds = failure
        .since
        .duration_since(std::time::UNIX_EPOCH)
        .ok()?
        .as_secs();
    let time = glib::DateTime::from_unix_local(seconds.try_into().ok()?)
        .and_then(|time| time.format("%x %X"))
        .ok()?;
    Some(format!("{time}\n{}", failure.reason))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::state::Report;
    use crate::testing::{Desktop, button, find, until};

    fn page(store: &Store) -> (adw::PreferencesPage, Keeper) {
        let keeper = Keeper::new(store.clone());
        let page = build(store, &Poller::new(store.clone()), &keeper);
        (page, keeper)
    }

    fn action_row(page: &adw::PreferencesPage, title: &str) -> adw::ActionRow {
        find(page, |row: &adw::ActionRow| row.title() == title).unwrap()
    }

    fn subtitle(page: &adw::PreferencesPage, title: &str) -> String {
        action_row(page, title)
            .subtitle()
            .unwrap_or_default()
            .to_string()
    }

    #[test]
    fn a_french_desktop_shows_french_texts() {
        let _desktop = Desktop::start_in("fr_FR");
        let store = Store::default();
        let (page, _keeper) = page(&store);

        store.update(|state| {
            state.daemon_answered(Report {
                playback: Playback::Paused,
                warning: None,
                version: Some(Version {
                    major: 0,
                    minor: 12,
                    patch: 0,
                }),
                monitors: None,
            });
        });

        assert_eq!(subtitle(&page, "État"), "Connecté");
        assert_eq!(subtitle(&page, "Lecture"), "En pause");
        assert_eq!(
            subtitle(&page, "Transitions personnalisées"),
            "Non, il faut wallr 0.13.0 ou une version plus récente"
        );
        // Errors are translated where they are made, not by a view.
        assert_eq!(
            crate::error::Error::NoRuntimeDir.to_string(),
            "XDG_RUNTIME_DIR n’est pas définie, le socket de wallr est donc introuvable"
        );
    }

    #[test]
    fn the_daemon_rows_follow_the_connection() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let (page, _keeper) = page(&store);
        assert_eq!(subtitle(&page, "Status"), "Checking…");
        assert_eq!(subtitle(&page, "Version"), "Unknown");
        assert_eq!(subtitle(&page, "Custom transitions"), "Unknown");
        assert_eq!(subtitle(&page, "Playback"), "Unknown");

        store.update(|state| {
            state.daemon_answered(Report {
                playback: Playback::Paused,
                warning: Some("matugen failed".into()),
                version: Some(Version {
                    major: 0,
                    minor: 12,
                    patch: 0,
                }),
                monitors: None,
            });
        });

        assert_eq!(subtitle(&page, "Status"), "Connected");
        assert_eq!(subtitle(&page, "Version"), "0.12.0");
        assert_eq!(subtitle(&page, "Supported version"), "Yes");
        assert_eq!(
            subtitle(&page, "Custom transitions"),
            "No, this needs wallr 0.13.0 or newer"
        );
        assert_eq!(subtitle(&page, "Playback"), "Paused");
        assert_eq!(subtitle(&page, "Warning"), "matugen failed");
        assert!(!action_row(&page, "Last connection problem").get_visible());

        store.update(|state| state.daemon_lost("no socket".into(), "start wallr".into()));

        assert_eq!(subtitle(&page, "Status"), "no socket\nstart wallr");
        assert!(!action_row(&page, "Warning").get_visible());
    }

    #[test]
    fn check_again_finds_a_daemon_and_keeps_the_last_problem() {
        let desktop = Desktop::start();
        let store = Store::default();
        let (page, _keeper) = page(&store);

        button(&page, "Check again").emit_clicked();
        until("the daemon is missed", || {
            store.read(|state| matches!(state.connection, Connection::Unavailable { .. }))
        });
        let _daemon = desktop.wallr();
        button(&page, "Check again").emit_clicked();
        until("the daemon answers", || {
            subtitle(&page, "Status") == "Connected"
        });

        assert!(subtitle(&page, "Socket").ends_with("run/wallr.sock"));
        assert!(action_row(&page, "Last connection problem").get_visible());
        assert!(subtitle(&page, "Last connection problem").contains("wallr.sock"));
    }

    #[test]
    fn the_preference_controls_show_and_change_the_preferences() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let (page, keeper) = page(&store);
        let preview = find(&page, |_: &adw::SwitchRow| true).unwrap();
        let scheme = find(&page, |_: &adw::ComboRow| true).unwrap();
        assert!(!preview.is_sensitive());
        keeper.load(|| {});
        until("the preferences are read", || preview.is_sensitive());

        preview.set_active(false);
        scheme.set_selected(2);

        let preferences = store.read(|state| state.preferences);
        assert!(!preferences.preview_on_select);
        assert_eq!(preferences.color_scheme, ColorScheme::Dark);
    }
}
