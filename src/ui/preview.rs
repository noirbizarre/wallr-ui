//! The wallpaper preview view. So far it shows what is selected; previewing on
//! the monitors is issue #6.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;

use adw::prelude::*;
use adw::{glib, gtk};

use super::store::Store;
use super::thumbnails;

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
        .build();
    let icon = gtk::Image::builder().pixel_size(96).vexpand(true).build();
    let name = gtk::Label::builder()
        .css_classes(["title-2"])
        .wrap(true)
        .wrap_mode(gtk::pango::WrapMode::WordChar)
        .build();
    let note = gtk::Label::builder()
        .label("Previewing on the monitors is not available yet.")
        .css_classes(["dim-label"])
        .wrap(true)
        .build();
    let selected = gtk::Box::new(gtk::Orientation::Vertical, 12);
    selected.set_margin_top(12);
    selected.set_margin_bottom(12);
    selected.set_margin_start(12);
    selected.set_margin_end(12);
    selected.append(&picture);
    selected.append(&icon);
    selected.append(&name);
    selected.append(&note);

    let pages = gtk::Stack::new();
    pages.add_named(&empty, Some("empty"));
    pages.add_named(&selected, Some("selected"));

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
