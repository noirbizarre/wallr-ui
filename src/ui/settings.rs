//! The settings view. So far it reports the daemon connection; the rest is
//! issue #11.

use adw::glib;
use adw::prelude::*;

use super::store::Store;
use crate::state::Connection;

pub(crate) fn build(store: &Store) -> adw::PreferencesPage {
    let status = adw::ActionRow::builder()
        .title("Status")
        // Error texts contain paths, which must not be parsed as markup.
        .use_markup(false)
        .subtitle_selectable(true)
        .build();
    store.subscribe(glib::clone!(
        #[weak]
        status,
        move |state| status.set_subtitle(&describe(&state.connection))
    ));

    let daemon = adw::PreferencesGroup::builder()
        .title("wallr daemon")
        .build();
    daemon.add(&status);

    let page = adw::PreferencesPage::new();
    page.add(&daemon);
    page
}

fn describe(connection: &Connection) -> String {
    match connection {
        Connection::Checking => "Checking…".into(),
        Connection::Reachable => "Running".into(),
        Connection::Unavailable { reason, help } => format!("{reason}\n{help}"),
    }
}
