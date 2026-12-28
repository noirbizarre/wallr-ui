//! The wallpaper preview view: the selected wallpaper, the settings to try on
//! the monitors, and what the preview replaced.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use adw::{glib, gtk};

use super::store::Store;
use super::thumbnails;
use crate::state::{Action, AppState, Connection, Format, ScalingMode};

/// Large enough for the whole window.
const SIZE: u32 = 1600;

pub(crate) fn build(store: &Store) -> gtk::Stack {
    let empty = adw::StatusPage::builder()
        .icon_name("image-x-generic-symbolic")
        .title("No wallpaper selected")
        .description("Choose one in the library.")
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

    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .child(&selected)
        .build();

    let pages = gtk::Stack::new();
    pages.add_named(&empty, Some("empty"));
    pages.add_named(&scrolled, Some("selected"));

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
            let wallpaper = state.workflow.draft().wallpaper.clone();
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
    pages
}

/// The settings to try, and where the preview stands.
fn controls(store: &Store) -> gtk::Box {
    let labels = ScalingMode::ALL.map(ScalingMode::label);
    let scaling = adw::ComboRow::builder()
        .title("Scaling")
        .model(&gtk::StringList::new(&labels))
        .build();
    scaling.connect_selected_notify(glib::clone!(
        #[strong]
        store,
        move |row| {
            if let Some(&mode) = ScalingMode::ALL.get(row.selected() as usize) {
                store.update(|state| state.workflow.edit(|draft| draft.scaling = mode));
            }
        }
    ));
    // 240 is the most wallr accepts.
    let fps = adw::SpinRow::with_range(0.0, 240.0, 1.0);
    fps.set_title("Frame rate limit");
    fps.set_subtitle("0 keeps wallr's setting");
    fps.connect_value_notify(glib::clone!(
        #[strong]
        store,
        move |row| {
            let value = row.value() as u32;
            let limit = (value > 0).then_some(value);
            store.update(|state| state.workflow.edit(|draft| draft.fps = limit));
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
            let draft = state.workflow.draft();
            if let Some(position) = ScalingMode::ALL.iter().position(|&m| m == draft.scaling) {
                scaling.set_selected(position as u32);
            }
            fps.set_value(draft.fps.unwrap_or(0).into());
            let video = draft.wallpaper.as_deref().and_then(Format::of);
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
    let draft = state.workflow.draft();
    match preview.running() {
        Some(Action::Preview) => "Sending to the monitors…",
        Some(Action::Apply) => "Applying…",
        Some(Action::Cancel) => "Restoring the previous wallpapers…",
        None if !state.workflow.has_unapplied_changes() => "Applied.",
        None if state.connection != Connection::Reachable => {
            "Not applied. The preview waits for the wallr daemon."
        }
        None => match preview.problem() {
            Some((Action::Preview, _)) => "Not applied. The preview failed.",
            Some((Action::Apply, _)) => "Not applied. Apply failed.",
            Some((Action::Cancel, _)) => "Not applied. Cancel failed.",
            None if preview.shows(draft) => "Previewed on the monitors. Not applied.",
            None => "Not applied.",
        },
    }
}

/// `None` until a preview has replaced something.
fn describe_previous(state: &AppState) -> Option<String> {
    let previous = state.preview.previous()?;
    if previous.is_empty() {
        return Some("The wallpapers displayed before the preview are not known.".into());
    }
    let lines: Vec<_> = previous
        .iter()
        .map(|(monitor, path)| {
            let name = path.file_name().unwrap_or(path.as_os_str());
            format!("{monitor}: {}", name.to_string_lossy())
        })
        .collect();
    Some(format!(
        "Before the preview\n{}\nCancel restores them with Fill scaling and wallr's frame rate.",
        lines.join("\n")
    ))
}
