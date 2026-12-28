//! The wallpaper preview view: the selected wallpaper, the settings to try on
//! the monitors, and what the preview replaced.

use std::cell::{Cell, RefCell};
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use adw::{glib, gtk};

use super::store::Store;
use super::{effects, monitors, thumbnails, transition};
use crate::i18n::{tr, trf};
use crate::state::{Action, AppState, Connection, Format, ScalingMode};

/// Large enough for the whole window.
const SIZE: u32 = 1600;

pub(crate) fn build(store: &Store) -> gtk::ScrolledWindow {
    let empty = adw::StatusPage::builder()
        .icon_name("image-x-generic-symbolic")
        .title(tr("No wallpaper selected"))
        .description(tr("Choose one in the library."))
        .build();

    let picture = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Contain)
        .vexpand(true)
        // Keeps the image visible above the settings in a low window.
        .height_request(160)
        .build();
    let icon = gtk::Image::builder().pixel_size(96).vexpand(true).build();
    let name = gtk::Label::builder()
        .css_classes(["title-2"])
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .build();
    let selected = gtk::Box::new(gtk::Orientation::Vertical, 12);
    selected.set_margin_top(12);
    selected.set_margin_bottom(12);
    selected.set_margin_start(12);
    selected.set_margin_end(12);
    selected.append(&picture);
    selected.append(&icon);
    selected.append(&name);
    selected.append(&controls(store));

    let pages = gtk::Stack::new();
    pages.add_named(&empty, Some("empty"));
    pages.add_named(&selected, Some("selected"));
    pages.set_vexpand(true);

    let showing: Rc<RefCell<Option<PathBuf>>> = Rc::default();
    store.subscribe(glib::clone!(
        #[weak]
        pages,
        #[weak]
        picture,
        #[weak]
        icon,
        #[weak]
        name,
        move |state| {
            let wallpaper = state.choice().wallpaper.clone();
            if *showing.borrow() == wallpaper {
                return;
            }
            showing.replace(wallpaper.clone());
            let Some(path) = wallpaper else {
                return pages.set_visible_child_name("empty");
            };
            name.set_text(
                &path
                    .file_name()
                    .unwrap_or(path.as_os_str())
                    .to_string_lossy(),
            );
            picture.set_paintable(None::<&adw::gdk::Paintable>);
            picture.set_visible(false);
            icon.set_icon_name(Some("image-x-generic-symbolic"));
            icon.set_visible(true);
            pages.set_visible_child_name("selected");
            let showing = Rc::clone(&showing);
            glib::spawn_future_local(async move {
                let texture = thumbnails::load(path.clone(), SIZE).await;
                // The user may have selected another one meanwhile.
                if showing.borrow().as_ref() != Some(&path) {
                    return;
                }
                // Videos end up here too, and keep the icon.
                if let Some(texture) = texture {
                    picture.set_paintable(Some(&texture));
                    picture.set_visible(true);
                    icon.set_visible(false);
                }
            });
        }
    ));

    // Above both pages: a monitor without a wallpaper must not hide the way to
    // select another one.
    let content = gtk::Box::new(gtk::Orientation::Vertical, 0);
    content.append(&monitors::build(store));
    content.append(&pages);
    // Below both pages: neither needs a selected wallpaper to be edited.
    let advanced = gtk::Box::new(gtk::Orientation::Vertical, 12);
    advanced.set_margin_bottom(12);
    advanced.set_margin_start(12);
    advanced.set_margin_end(12);
    advanced.append(&transition::build(store));
    advanced.append(&effects::build(store));
    content.append(&advanced);
    gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&content)
        .build()
}

/// The settings to try, and where the preview stands.
fn controls(store: &Store) -> gtk::Box {
    // Set while the controls show another choice, which is not an edit: it
    // would copy one monitor's settings to every targeted one.
    let syncing = Rc::new(Cell::new(false));
    let labels = ScalingMode::ALL.map(|mode| tr(mode.label()));
    let scaling = adw::ComboRow::builder()
        .title(tr("Scaling"))
        .model(&gtk::StringList::new(&labels))
        .build();
    scaling.connect_selected_notify(glib::clone!(
        #[strong]
        store,
        #[strong]
        syncing,
        move |row| {
            if !syncing.get()
                && let Some(&mode) = ScalingMode::ALL.get(row.selected() as usize)
            {
                store.update(|state| state.edit(|choice| choice.scaling = mode));
            }
        }
    ));
    // 240 is the most wallr accepts.
    let fps = adw::SpinRow::with_range(0.0, 240.0, 1.0);
    fps.set_title(tr("Frame rate limit"));
    fps.set_subtitle(tr("0 keeps wallr's setting"));
    fps.connect_value_notify(glib::clone!(
        #[strong]
        store,
        #[strong]
        syncing,
        move |row| {
            if syncing.get() {
                return;
            }
            let value = row.value() as u32;
            let limit = (value > 0).then_some(value);
            store.update(|state| state.edit(|choice| choice.fps = limit));
        }
    ));
    let settings = adw::PreferencesGroup::new();
    settings.add(&scaling);
    settings.add(&fps);

    let status = gtk::Label::builder().wrap(true).build();
    let previous = gtk::Label::builder()
        .css_classes(["dim-label"])
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .justify(gtk::Justification::Center)
        .build();

    store.subscribe(glib::clone!(
        #[weak]
        scaling,
        #[weak]
        fps,
        #[weak]
        status,
        #[weak]
        previous,
        move |state| {
            let choice = state.choice();
            syncing.set(true);
            if let Some(position) = ScalingMode::ALL.iter().position(|&m| m == choice.scaling) {
                scaling.set_selected(position as u32);
            }
            fps.set_value(choice.fps.unwrap_or(0).into());
            syncing.set(false);
            let video = choice.wallpaper.as_deref().and_then(Format::of);
            fps.set_visible(video.is_some_and(Format::is_video));
            status.set_text(describe(state));
            let before = describe_previous(state);
            previous.set_visible(before.is_some());
            previous.set_text(&before.unwrap_or_default());
        }
    ));

    let controls = gtk::Box::new(gtk::Orientation::Vertical, 12);
    controls.append(&settings);
    controls.append(&status);
    controls.append(&previous);
    controls
}

fn describe(state: &AppState) -> &'static str {
    let preview = &state.preview;
    match preview.running() {
        Some(Action::Preview) => tr("Sending to the monitors…"),
        Some(Action::Apply) => tr("Applying…"),
        Some(Action::Cancel) => tr("Restoring the previous wallpapers…"),
        None if !state.workflow.has_unapplied_changes() => tr("Applied."),
        None if state.connection != Connection::Reachable => {
            tr("Not applied. The preview waits for the wallr daemon.")
        }
        None => match preview.problem() {
            Some((Action::Preview, _)) => tr("Not applied. The preview failed."),
            Some((Action::Apply, _)) => tr("Not applied. Apply failed."),
            Some((Action::Cancel, _)) => tr("Not applied. Cancel failed."),
            None if state.previews_draft() => tr("Previewed on the monitors. Not applied."),
            None if !state.preferences.preview_on_select => {
                tr("Not applied. Preview is turned off in Settings.")
            }
            None => tr("Not applied."),
        },
    }
}

/// `None` until a preview has replaced something.
fn describe_previous(state: &AppState) -> Option<String> {
    let previous = state.preview.previous()?;
    if previous.is_empty() {
        return Some(tr("The wallpapers displayed before the preview are not known.").into());
    }
    let lines: Vec<_> = previous
        .iter()
        .map(|(monitor, path)| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            trf(
                "{monitor}: {file}",
                &[("monitor", monitor), ("file", &name.to_string_lossy())],
            )
        })
        .collect();
    Some(trf(
        "Before the preview\n{wallpapers}\nCancel restores them with Fill scaling and wallr's frame rate.",
        &[("wallpapers", &lines.join("\n"))],
    ))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;
    use rstest::rstest;

    use super::*;
    use crate::state::{Problem, Report};
    use crate::testing::{Desktop, find, label, until};

    fn choose(store: &Store, wallpaper: PathBuf) {
        store.update(|state| state.edit(|choice| choice.wallpaper = Some(wallpaper.clone())));
    }

    /// The name of the page on screen.
    fn page(view: &gtk::ScrolledWindow) -> String {
        find(view, |stack: &gtk::Stack| {
            stack.child_by_name("selected").is_some()
        })
        .unwrap()
        .visible_child_name()
        .unwrap()
        .into()
    }

    #[test]
    fn the_selected_image_is_shown_with_its_name() {
        let desktop = Desktop::start();
        let image = desktop.image("walls/lake.png");
        let store = Store::default();
        let view = build(&store);
        let _window = desktop.show(&view);
        assert_eq!(page(&view), "empty");

        choose(&store, image);

        assert_eq!(page(&view), "selected");
        assert!(label(&view, "lake.png").is_some());
        until("the image is loaded", || {
            find(&view, |picture: &gtk::Picture| {
                picture.paintable().is_some() && picture.get_visible()
            })
            .is_some()
        });
    }

    #[test]
    fn a_video_keeps_an_icon_and_offers_a_frame_rate_limit() {
        let desktop = Desktop::start();
        let video = desktop.file("walls/waves.mp4", "");
        let image = desktop.image("walls/lake.png");
        let store = Store::default();
        let view = build(&store);
        let _window = desktop.show(&view);
        let fps = find(&view, |_: &adw::SpinRow| true).unwrap();

        choose(&store, video);

        assert!(fps.get_visible());
        fps.set_value(30.0);
        assert_eq!(store.read(|state| state.choice().fps), Some(30));
        fps.set_value(0.0);
        assert_eq!(store.read(|state| state.choice().fps), None);

        choose(&store, image);

        assert!(!fps.get_visible());
    }

    #[test]
    fn choosing_a_scaling_mode_edits_the_draft() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let view = build(&store);
        let scaling = find(&view, |_: &adw::ComboRow| true).unwrap();

        scaling.set_selected(1);

        assert_eq!(store.read(|state| state.choice().scaling), ScalingMode::Fit);
    }

    fn edited() -> AppState {
        let mut state = AppState::default();
        state.daemon_answered(Report {
            playback: crate::state::Playback::Running,
            warning: None,
            version: None,
            monitors: None,
        });
        state.edit(|choice| choice.wallpaper = Some("/walls/a.png".into()));
        state
    }

    fn failed(begin: impl FnOnce(&mut AppState)) -> AppState {
        let mut state = edited();
        begin(&mut state);
        for request in state.preview.requests().to_vec() {
            let problem = Problem {
                reason: "refused".into(),
                help: "retry".into(),
            };
            state.answered(&request, false, Some(problem));
        }
        state.finish();
        state
    }

    fn previewing() -> AppState {
        let mut state = edited();
        send(&mut state);
        state
    }

    fn send(state: &mut AppState) {
        let requests = state.next_preview().unwrap();
        state.preview.begin(Action::Preview, requests);
    }

    fn previewed() -> AppState {
        let mut state = previewing();
        state.finish();
        state
    }

    fn applying() -> AppState {
        let mut state = edited();
        state.begin_apply();
        state
    }

    #[rstest]
    #[case::nothing_pending(AppState::default(), "Applied.")]
    #[case::sending(previewing(), "Sending to the monitors…")]
    #[case::applying(applying(), "Applying…")]
    #[case::previewed(previewed(), "Previewed on the monitors. Not applied.")]
    #[case::not_sent_yet(edited(), "Not applied.")]
    #[case::refused_preview(failed(send), "Not applied. The preview failed.")]
    #[case::refused_apply(
        failed(|state| {
            state.begin_apply();
        }),
        "Not applied. Apply failed."
    )]
    fn the_status_says_where_the_preview_stands(#[case] state: AppState, #[case] expected: &str) {
        assert_eq!(describe(&state), expected);
    }

    #[test]
    fn showing_another_monitors_choice_edits_nothing() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let _view = build(&store);
        store.update(|state| {
            state.select_monitor("DP-1", true);
            state.edit(|choice| choice.scaling = ScalingMode::Fit);
        });
        let draft = store.read(|state| state.workflow.draft().clone());

        store.update(|state| {
            state.select_monitor("DP-2", true);
            state.select_monitor("DP-1", false);
        });
        store.update(|state| state.select_monitor("DP-2", false));

        assert_eq!(store.read(|state| state.workflow.draft().clone()), draft);
    }

    #[test]
    fn the_status_says_that_preview_is_turned_off() {
        let mut state = edited();
        state.preferences.preview_on_select = false;

        assert_eq!(
            describe(&state),
            "Not applied. Preview is turned off in Settings."
        );
    }

    #[test]
    fn the_status_says_that_the_preview_waits_for_the_daemon() {
        let mut state = edited();
        state.daemon_lost("gone".into(), "start it".into());

        assert_eq!(
            describe(&state),
            "Not applied. The preview waits for the wallr daemon."
        );
    }

    #[test]
    fn what_the_preview_replaced_is_listed_by_monitor() {
        let mut state = AppState::default();
        assert_eq!(describe_previous(&state), None);

        state.preview.remember_previous(Vec::new());
        assert_eq!(
            describe_previous(&state).unwrap(),
            "The wallpapers displayed before the preview are not known."
        );

        state
            .preview
            .remember_previous(vec![("DP-1".into(), "/walls/before.jpg".into())]);
        assert!(
            describe_previous(&state)
                .unwrap()
                .contains("DP-1: before.jpg\n")
        );
    }
}
