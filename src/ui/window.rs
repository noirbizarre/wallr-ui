//! The main window: navigation between the views, and the connection banner.

use adw::glib;
use adw::prelude::*;

use super::connection::Poller;
use super::scanner::Scanner;
use super::store::Store;
use super::{actions, library, preview, previewer, settings};
use crate::state::{Action, Connection};

pub(crate) fn build(app: &adw::Application) -> adw::ApplicationWindow {
    let store = Store::default();
    let poller = Poller::new(store.clone());

    let scanner = Scanner::new(store.clone());

    let views = adw::ViewStack::new();
    let open_preview = glib::clone!(
        #[weak]
        views,
        move || views.set_visible_child_name("preview")
    );
    views.add_titled_with_icon(
        &library::build(&store, &scanner, open_preview),
        Some("library"),
        "Library",
        "view-grid-symbolic",
    );
    views.add_titled_with_icon(
        &preview::build(&store),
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
    content.add_top_bar(&banner(&store, &poller));
    content.add_top_bar(&preview_banner(&store));
    content.set_content(Some(&views));
    content.add_bottom_bar(&actions::bar(&store));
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

    previewer::follow(&store);
    poller.follow(&window);
    scanner.start();
    window
}

/// Shown above every view while wallr cannot be used.
fn banner(store: &Store, poller: &Poller) -> adw::Banner {
    let banner = adw::Banner::builder().button_label("Retry").build();
    banner.connect_button_clicked(glib::clone!(
        #[strong]
        poller,
        move |_| poller.retry()
    ));
    store.subscribe(glib::clone!(
        #[weak]
        banner,
        move |state| {
            let title = match state.connection {
                Connection::Unavailable { .. } => Some("The wallr daemon is not available"),
                Connection::Incompatible { .. } => Some("The wallr daemon is too old"),
                Connection::Checking | Connection::Reachable => None,
            };
            if let Some(title) = title {
                banner.set_title(title);
            }
            banner.set_revealed(title.is_some());
        }
    ));
    banner
}

/// Above every view, since a selection in the library sends a preview.
/// Reports a failed preview, apply or cancel.
fn preview_banner(store: &Store) -> adw::Banner {
    let banner = adw::Banner::builder()
        .button_label("Retry")
        // wallr's messages contain paths, which must not be parsed as markup.
        .use_markup(false)
        .build();
    banner.connect_button_clicked(glib::clone!(
        #[strong]
        store,
        move |_| match store.read(|state| state.preview.problem().map(|(action, _)| action)) {
            Some(Action::Apply) => actions::apply(&store),
            Some(Action::Cancel) => actions::cancel(&store),
            Some(Action::Preview) | None => store.update(|state| state.preview.retry()),
        }
    ));
    store.subscribe(glib::clone!(
        #[weak]
        banner,
        move |state| {
            // The connection banner already explains an unreachable daemon.
            let problem = state
                .preview
                .problem()
                .filter(|_| state.connection == Connection::Reachable);
            if let Some((action, problem)) = problem {
                let failed = match action {
                    Action::Preview => "The preview failed",
                    Action::Apply => "Apply failed",
                    Action::Cancel => "Cancel failed",
                };
                banner.set_title(&format!("{failed}: {}. {}", problem.reason, problem.help));
            }
            banner.set_revealed(problem.is_some());
        }
    ));
    banner
}
