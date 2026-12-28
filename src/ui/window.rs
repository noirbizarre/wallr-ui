//! The main window: navigation between the views, and the connection banner.

use adw::prelude::*;
use adw::{gio, glib};
use miette::Diagnostic;

use super::store::Store;
use super::{library, preview, settings};
use crate::state::Connection;
use crate::{error, wallr};

pub(crate) fn build(app: &adw::Application) -> adw::ApplicationWindow {
    let store = Store::default();

    let views = adw::ViewStack::new();
    views.add_titled_with_icon(
        &library::build(),
        Some("library"),
        "Library",
        "view-grid-symbolic",
    );
    views.add_titled_with_icon(
        &preview::build(),
        Some("preview"),
        "Preview",
        "image-x-generic-symbolic",
    );
    views.add_titled_with_icon(
        &settings::build(&store),
        Some("settings"),
        "Settings",
        "emblem-system-symbolic",
    );

    let switcher = adw::ViewSwitcher::builder()
        .stack(&views)
        .policy(adw::ViewSwitcherPolicy::Wide)
        .build();
    let header = adw::HeaderBar::builder().title_widget(&switcher).build();
    let bottom_switcher = adw::ViewSwitcherBar::builder().stack(&views).build();

    let content = adw::ToolbarView::new();
    content.add_top_bar(&header);
    content.add_top_bar(&banner(&store));
    content.set_content(Some(&views));
    content.add_bottom_bar(&bottom_switcher);

    let window = adw::ApplicationWindow::builder()
        .application(app)
        .title("wallr-ui")
        .default_width(800)
        .default_height(600)
        // libadwaita requires a minimum size on a window with breakpoints.
        .width_request(360)
        .height_request(294)
        .content(&content)
        .build();

    // Too narrow for the switcher in the header: move it to the bottom.
    let narrow = adw::Breakpoint::new(adw::BreakpointCondition::new_length(
        adw::BreakpointConditionLengthType::MaxWidth,
        550.0,
        adw::LengthUnit::Sp,
    ));
    narrow.add_setter(&bottom_switcher, "reveal", Some(&true.to_value()));
    narrow.add_setter(
        &header,
        "title-widget",
        Some(&None::<adw::gtk::Widget>.to_value()),
    );
    window.add_breakpoint(narrow);

    check_connection(&store);
    window
}

/// Shown above every view while wallr cannot be reached.
fn banner(store: &Store) -> adw::Banner {
    let banner = adw::Banner::builder()
        .title("The wallr daemon is not available")
        .button_label("Retry")
        .build();
    banner.connect_button_clicked(glib::clone!(
        #[strong]
        store,
        move |_| check_connection(&store)
    ));
    store.subscribe(glib::clone!(
        #[weak]
        banner,
        move |state| {
            banner.set_revealed(matches!(state.connection, Connection::Unavailable { .. }));
        }
    ));
    banner
}

/// Check the daemon on a worker thread, so a stuck socket never freezes the
/// window.
fn check_connection(store: &Store) {
    store.update(|state| state.connection = Connection::Checking);
    let store = store.clone();
    glib::spawn_future_local(async move {
        let connection = match gio::spawn_blocking(wallr::check).await {
            Ok(Ok(())) => Connection::Reachable,
            Ok(Err(error)) => unavailable(&error),
            // The worker panicked; the panic hook has already reported it.
            Err(_) => Connection::Unavailable {
                reason: "The connection check crashed".into(),
                help: "Retry, and report the problem if it happens again.".into(),
            },
        };
        store.update(|state| state.connection = connection);
    });
}

/// Flatten an error into what a view can show: what failed and what to do.
fn unavailable(error: &error::Error) -> Connection {
    let reason = match std::error::Error::source(error) {
        Some(source) => format!("{error}: {source}"),
        None => error.to_string(),
    };
    Connection::Unavailable {
        reason,
        help: error
            .help()
            .map(|help| help.to_string())
            .unwrap_or_default(),
    }
}
