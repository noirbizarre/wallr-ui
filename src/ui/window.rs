//! The main window: navigation between the views, and the connection banner.

use std::cell::Cell;

use adw::glib;
use adw::prelude::*;

use super::connection::Poller;
use super::preferences::Keeper;
use super::scanner::Scanner;
use super::store::Store;
use super::{actions, library, preview, previewer, settings};
use crate::i18n::{tr, trf};
use crate::state::{Action, Connection};

pub(crate) fn build(app: &adw::Application) -> adw::ApplicationWindow {
    let store = Store::default();
    let poller = Poller::new(store.clone());

    let scanner = Scanner::new(store.clone());
    let keeper = Keeper::new(store.clone());

    let views = adw::ViewStack::new();
    let open_preview = glib::clone!(
        #[weak]
        views,
        move || views.set_visible_child_name("preview")
    );
    views.add_titled_with_icon(
        &library::build(&store, &scanner, open_preview),
        Some("library"),
        tr("Library"),
        "view-grid-symbolic",
    );
    views.add_titled_with_icon(
        &preview::build(&store),
        Some("preview"),
        tr("Preview"),
        "image-x-generic-symbolic",
    );
    views.add_titled_with_icon(
        &settings::build(&store, &poller, &keeper),
        Some("settings"),
        tr("Settings"),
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
    content.add_top_bar(&save_banner(&store));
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
        .content(&saved_toasts(&store, &content))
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
    // The library is scanned afterwards, so that no wallpaper can be selected,
    // and previewed, before the preferences say whether to.
    keeper.load(move || scanner.start());
    window
}

/// Says that a save reached the file, which the bar alone does not show once it
/// is hidden.
fn saved_toasts(store: &Store, content: &adw::ToolbarView) -> adw::ToastOverlay {
    let overlay = adw::ToastOverlay::new();
    overlay.set_child(Some(content));
    let shown = Cell::new(0);
    store.subscribe(glib::clone!(
        #[weak]
        overlay,
        move |state| {
            if shown.replace(state.save.count) != state.save.count {
                overlay.add_toast(adw::Toast::new(tr("Saved to wallr's configuration")));
            }
        }
    ));
    overlay
}

fn save_banner(store: &Store) -> adw::Banner {
    let banner = adw::Banner::builder()
        .button_label(tr("Retry"))
        // The messages contain paths, which must not be parsed as markup.
        .use_markup(false)
        .build();
    banner.connect_button_clicked(glib::clone!(
        #[strong]
        store,
        move |_| {
            if store.read(|state| state.save.problem.is_some()) {
                return actions::save(&store);
            }
            let store = store.clone();
            glib::spawn_future_local(async move { actions::reload(&store).await });
        }
    ));
    store.subscribe(glib::clone!(
        #[weak]
        banner,
        move |state| {
            // Nothing is left to retry once the choice is cancelled.
            let failed = state
                .save
                .problem
                .as_ref()
                .filter(|_| state.has_unsaved_changes())
                .map(|problem| (tr("Save failed"), problem));
            let not_displayed = state
                .save
                .reload_problem
                .as_ref()
                .map(|problem| (tr("Image effects saved, but not displayed"), problem));
            let shown = failed.or(not_displayed);
            if let Some((what, problem)) = shown {
                banner.set_title(&trf(
                    "{what}: {reason}. {help}",
                    &[
                        ("what", what),
                        ("reason", &problem.reason),
                        ("help", &problem.help),
                    ],
                ));
            }
            banner.set_revealed(shown.is_some());
        }
    ));
    banner
}

/// Shown above every view while wallr cannot be used.
fn banner(store: &Store, poller: &Poller) -> adw::Banner {
    let banner = adw::Banner::builder().button_label(tr("Retry")).build();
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
                Connection::Unavailable { .. } => Some(tr("The wallr daemon is not available")),
                Connection::Incompatible { .. } => Some(tr("The wallr daemon is too old")),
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
        .button_label(tr("Retry"))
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
                // Without preview on select, nothing sends a preview again.
                let repeatable = action != Action::Preview || state.preferences.preview_on_select;
                banner.set_button_label(Some(if repeatable {
                    tr("Retry")
                } else {
                    tr("Dismiss")
                }));
                let failed = match action {
                    Action::Preview => tr("The preview failed"),
                    Action::Apply => tr("Apply failed"),
                    Action::Cancel => tr("Cancel failed"),
                };
                banner.set_title(&trf(
                    "{what}: {reason}. {help}",
                    &[
                        ("what", failed),
                        ("reason", &problem.reason),
                        ("help", &problem.help),
                    ],
                ));
            }
            banner.set_revealed(problem.is_some());
        }
    ));
    banner
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::testing::{Desktop, all, button, find, label, until};

    fn application() -> adw::Application {
        let app = adw::Application::builder()
            .application_id(crate::ui::APP_ID)
            .flags(adw::gio::ApplicationFlags::NON_UNIQUE)
            .build();
        app.register(adw::gio::Cancellable::NONE).unwrap();
        app
    }

    /// The banners for the connection, the monitors and saving.
    fn banners(window: &adw::ApplicationWindow) -> [adw::Banner; 3] {
        let banners: Vec<_> = all::<adw::Banner>(window)
            .into_iter()
            // The library has a banner of its own, without a button.
            .filter(|banner| banner.button_label().is_some())
            .collect();
        banners.try_into().unwrap()
    }

    fn retry(banner: &adw::Banner) {
        banner.emit_by_name::<()>("button-clicked", &[]);
    }

    #[test]
    fn the_connection_banner_stays_until_the_daemon_answers() {
        let desktop = Desktop::start();
        let window = build(&application());
        window.present();
        let [connection, ..] = banners(&window);
        until("the daemon is found missing", || connection.is_revealed());
        assert_eq!(connection.title(), "The wallr daemon is not available");

        let daemon = desktop.wallr();
        daemon.behave(|wallr| wallr.version = "0.8.0");
        retry(&connection);
        until("the version is refused", || {
            connection.title() == "The wallr daemon is too old" && connection.is_revealed()
        });

        daemon.behave(|wallr| wallr.version = "0.13.0");
        retry(&connection);
        until("the banner is gone", || !connection.is_revealed());
    }

    #[test]
    fn a_wallpaper_is_chosen_previewed_and_applied_from_the_window() {
        let desktop = Desktop::start();
        desktop.file(
            "config/user-dirs.dirs",
            "XDG_PICTURES_DIR=\"$HOME/Pictures\"\n",
        );
        desktop.image("Pictures/lake.png");
        let daemon = desktop.wallr();
        daemon.behave(|wallr| wallr.refusal = Some("daemon is paused"));
        let window = build(&application());
        window.present();
        let [_, problem, _] = banners(&window);
        let views = find(&window, |_: &adw::ViewStack| true).unwrap();
        let grid = find(&window, |_: &gtk::GridView| true).unwrap();
        until("the tile is on screen", || {
            label(&grid, "lake.png").is_some()
        });

        grid.emit_by_name::<()>("activate", &[&0_u32]);

        assert_eq!(views.visible_child_name().as_deref(), Some("preview"));
        until("the preview is refused", || problem.is_revealed());
        assert!(problem.title().starts_with("The preview failed:"));

        daemon.behave(|wallr| wallr.refusal = None);
        retry(&problem);
        until("the preview is sent again", || daemon.previews().len() == 2);
        // Apply is ignored while a request is running.
        until("the preview is shown", || {
            label(&window, "Previewed on the monitors. Not applied.").is_some()
        });
        assert!(!problem.is_revealed());

        daemon.behave(|wallr| wallr.refusal = Some("daemon is paused"));
        button(&window, "Apply").emit_clicked();
        until("apply is refused", || {
            problem.is_revealed() && problem.title().starts_with("Apply failed:")
        });

        daemon.behave(|wallr| wallr.refusal = None);
        retry(&problem);
        until("apply is retried", || {
            label(&window, "Applied.").is_some() && !problem.is_revealed()
        });

        let scaling = find(&window, |_: &adw::ComboRow| true).unwrap();
        scaling.set_selected(1);
        until("the new scaling is previewed", || {
            label(&window, "Previewed on the monitors. Not applied.").is_some()
        });
        daemon.behave(|wallr| wallr.refusal = Some("daemon is paused"));
        button(&window, "Cancel").emit_clicked();
        until("cancel is refused", || {
            problem.title().starts_with("Cancel failed:") && problem.is_revealed()
        });
        daemon.behave(|wallr| wallr.refusal = None);
        retry(&problem);
        until("cancel is retried", || scaling.selected() == 0);
    }

    #[test]
    fn without_preview_on_select_a_wallpaper_waits_and_a_failed_play_is_dismissed() {
        let desktop = Desktop::start();
        desktop.file(
            "config/wallr-ui/preferences.json",
            r#"{"preview_on_select":false}"#,
        );
        desktop.file(
            "config/user-dirs.dirs",
            "XDG_PICTURES_DIR=\"$HOME/Pictures\"\n",
        );
        desktop.image("Pictures/lake.png");
        let daemon = desktop.wallr();
        daemon.behave(|wallr| wallr.refusal = Some("render failed"));
        let window = build(&application());
        window.present();
        let [_, problem, _] = banners(&window);
        let grid = find(&window, |_: &gtk::GridView| true).unwrap();
        until("the tile is on screen", || {
            label(&grid, "lake.png").is_some()
        });

        grid.emit_by_name::<()>("activate", &[&0_u32]);
        until("the daemon answers", || {
            button(&window, "Apply").is_sensitive()
        });
        crate::testing::pass(std::time::Duration::from_secs(1));

        assert!(daemon.previews().is_empty());
        let play = button(&window, "Play transition");
        until("the transition can be played", || play.is_sensitive());
        play.emit_clicked();
        until("the failure is shown", || problem.is_revealed());
        assert_eq!(problem.button_label().as_deref(), Some("Dismiss"));
        retry(&problem);
        assert!(!problem.is_revealed());
    }

    #[test]
    fn a_failed_save_is_shown_until_a_retry_succeeds() {
        let desktop = Desktop::start();
        let file = desktop.file("config/wallr/config.yaml", "daemon: [unclosed\n");
        desktop.file(
            "config/user-dirs.dirs",
            "XDG_PICTURES_DIR=\"$HOME/Pictures\"\n",
        );
        desktop.image("Pictures/lake.png");
        let window = build(&application());
        window.present();
        let [.., failure] = banners(&window);
        let grid = find(&window, |_: &gtk::GridView| true).unwrap();
        until("the tile is on screen", || {
            label(&grid, "lake.png").is_some()
        });
        grid.emit_by_name::<()>("activate", &[&0_u32]);

        button(&window, "Save").emit_clicked();
        until("the failure is shown", || failure.is_revealed());
        assert!(failure.title().starts_with("Save failed:"));
        assert!(label(&window, "Saved to wallr's configuration").is_none());

        std::fs::write(&file, "").unwrap();
        retry(&failure);

        until("the success is shown", || {
            label(&window, "Saved to wallr's configuration").is_some()
        });
        assert!(!failure.is_revealed());
        assert!(std::fs::read_to_string(&file).unwrap().contains("lake.png"));
    }

    #[test]
    fn a_second_activation_presents_the_same_window() {
        let _desktop = Desktop::start();
        let app = application();

        crate::ui::activate(&app);
        crate::ui::activate(&app);

        assert_eq!(app.windows().len(), 1);
    }
}
