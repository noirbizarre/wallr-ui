//! The wallpaper library view: a grid of thumbnails to choose from.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use adw::{gio, glib, gtk};

use super::scanner::Scanner;
use super::store::Store;
use super::thumbnails::Thumbnails;
use crate::i18n::{tr, trf, trn};
use crate::state::{AppState, Filter, Library, Page, Target, Wallpaper};

const TILE_WIDTH: i32 = 200;
const TILE_HEIGHT: i32 = 125;

/// What the grid's filter and tiles read, copied from the state.
#[derive(Default)]
struct Shown {
    filter: Filter,
    favourites: Arc<BTreeSet<PathBuf>>,
}

/// `open_preview` is called when the user activates a wallpaper.
pub(super) fn build(
    store: &Store,
    scanner: &Scanner,
    open_preview: impl Fn() + 'static,
) -> gtk::Box {
    let shown = Rc::new(RefCell::new(Shown::default()));
    // Set while the view changes the selection itself, which is not a choice
    // of the user.
    let syncing = Rc::new(Cell::new(false));

    let items = gio::ListStore::new::<glib::BoxedAnyObject>();
    let filter = gtk::CustomFilter::new(glib::clone!(
        #[strong]
        shown,
        move |item| {
            let shown = shown.borrow();
            wallpaper(item)
                .is_some_and(|wallpaper| shown.filter.matches(&wallpaper, &shown.favourites))
        }
    ));
    let model = gtk::FilterListModel::new(Some(items.clone()), Some(filter.clone()));
    let selection = gtk::SingleSelection::builder()
        .model(&model)
        .autoselect(false)
        .can_unselect(true)
        .build();
    selection.connect_selected_item_notify(glib::clone!(
        #[strong]
        store,
        #[strong]
        syncing,
        move |selection| {
            if !syncing.get() {
                select(&store, selection.selected_item());
            }
        }
    ));

    let grid = gtk::GridView::builder()
        .model(&selection)
        .factory(&factory(scanner, &shown))
        .max_columns(12)
        .build();
    grid.connect_activate(glib::clone!(
        #[strong]
        store,
        move |grid, position| {
            let item = grid.model().and_then(|model| model.item(position));
            select(&store, item);
            open_preview();
        }
    ));
    let scrolled = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .child(&grid)
        .build();

    let pages = gtk::Stack::new();
    pages.set_vexpand(true);
    pages.add_named(&scrolled, Some("grid"));
    pages.add_named(&loading_page(), Some("loading"));
    let message = adw::StatusPage::new();
    pages.add_named(&message, Some("message"));

    let problem = adw::Banner::builder().use_markup(false).build();

    let view = gtk::Box::new(gtk::Orientation::Vertical, 0);
    view.append(&toolbar(store, scanner));
    view.append(&targeted(store));
    view.append(&problem);
    view.append(&pages);

    // The list currently in `items`, to rebuild the grid only when it changed.
    let listed: RefCell<Arc<Vec<Wallpaper>>> = RefCell::default();
    store.subscribe(glib::clone!(
        #[weak]
        pages,
        #[weak]
        message,
        #[weak]
        problem,
        #[weak]
        selection,
        move |state| {
            let library = &state.library;
            let refilter = {
                let mut shown = shown.borrow_mut();
                let changed = shown.filter != library.filter
                    || (library.filter.favourites_only && shown.favourites != library.favourites);
                shown.filter = library.filter.clone();
                shown.favourites = Arc::clone(&library.favourites);
                changed
            };
            syncing.set(true);
            if !Arc::ptr_eq(&listed.borrow(), &library.wallpapers) {
                listed.replace(Arc::clone(&library.wallpapers));
                let new: Vec<_> = library
                    .wallpapers
                    .iter()
                    .cloned()
                    .map(glib::BoxedAnyObject::new)
                    .collect();
                items.splice(0, items.n_items(), &new);
            } else if refilter {
                filter.changed(gtk::FilterChange::Different);
            }
            show_selection(&selection, state);
            syncing.set(false);
            show_page(&pages, &message, library);
            show_problem(&problem, library);
        }
    ));
    view
}

fn wallpaper(item: &glib::Object) -> Option<Wallpaper> {
    let boxed = item.downcast_ref::<glib::BoxedAnyObject>()?;
    Some(boxed.borrow::<Wallpaper>().clone())
}

fn select(store: &Store, item: Option<glib::Object>) {
    // Nothing selected happens when a search hides the wallpaper, which must
    // not discard the user's choice.
    if let Some(wallpaper) = item.as_ref().and_then(wallpaper) {
        store.update(|state| {
            state.edit(|choice| choice.wallpaper = Some(wallpaper.path.clone()));
        });
    }
}

/// Highlight the draft's wallpaper, which a new or filtered list may have
/// moved.
fn show_selection(selection: &gtk::SingleSelection, state: &AppState) {
    let chosen = state.choice().wallpaper.as_ref();
    let is_chosen = |item: Option<glib::Object>| {
        item.as_ref()
            .and_then(wallpaper)
            .is_some_and(|wallpaper| Some(&wallpaper.path) == chosen)
    };
    // A cancel can leave nothing chosen, and the highlight must go with it.
    if chosen.is_none() {
        return selection.set_selected(gtk::INVALID_LIST_POSITION);
    }
    if is_chosen(selection.selected_item()) {
        return;
    }
    let position = (0..selection.n_items()).find(|&position| is_chosen(selection.item(position)));
    selection.set_selected(position.unwrap_or(gtk::INVALID_LIST_POSITION));
}

fn loading_page() -> gtk::Box {
    let spinner = gtk::Spinner::builder()
        .spinning(true)
        .width_request(32)
        .height_request(32)
        .build();
    let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
    page.set_valign(gtk::Align::Center);
    page.set_halign(gtk::Align::Center);
    page.append(&spinner);
    page.append(&gtk::Label::new(Some(tr("Looking for wallpapers…"))));
    page
}

fn show_page(pages: &gtk::Stack, message: &adw::StatusPage, library: &Library) {
    let (icon, title, description) = match library.page() {
        Page::Grid => return pages.set_visible_child_name("grid"),
        Page::Loading => return pages.set_visible_child_name("loading"),
        Page::NoFolder => (
            "folder-symbolic",
            tr("No wallpaper folder"),
            tr("Add a folder with the Folders button.").to_owned(),
        ),
        Page::Unreadable => (
            "dialog-warning-symbolic",
            trn(
                "Cannot read the wallpaper folder",
                "Cannot read the wallpaper folders",
                library.scan_problems.len(),
            ),
            describe_problems(library),
        ),
        Page::Empty => (
            "folder-pictures-symbolic",
            tr("No wallpapers found"),
            tr("Add images or videos to your folders, then refresh.").to_owned(),
        ),
        Page::NoMatch => (
            "system-search-symbolic",
            tr("No matching wallpapers"),
            tr("Change the search or show all wallpapers.").to_owned(),
        ),
    };
    message.set_icon_name(Some(icon));
    message.set_title(title);
    // The description is read as markup, and paths may hold `<` or `&`.
    message.set_description(Some(&glib::markup_escape_text(&description)));
    pages.set_visible_child_name("message");
}

fn describe_problems(library: &Library) -> String {
    let problems: Vec<_> = library
        .scan_problems
        .iter()
        .map(|problem| format!("{}\n{}", problem.reason, problem.help))
        .collect();
    problems.join("\n\n")
}

fn show_problem(banner: &adw::Banner, library: &Library) {
    let text = match &library.settings_problem {
        Some(problem) => Some(trf(
            "{reason}. {help}",
            &[("reason", &problem.reason), ("help", &problem.help)],
        )),
        // With nothing to list, the page itself explains them.
        None if library.wallpapers.is_empty() || library.scan_problems.is_empty() => None,
        None => Some(describe_problems(library)),
    };
    banner.set_title(text.as_deref().unwrap_or_default());
    banner.set_revealed(text.is_some());
}

/// Which monitors a click changes, when not all of them.
fn targeted(store: &Store) -> gtk::Label {
    let label = gtk::Label::builder()
        .css_classes(["dim-label"])
        .wrap(true)
        .build();
    store.subscribe(glib::clone!(
        #[weak]
        label,
        move |state| {
            let text = match &state.target {
                Target::AllMonitors => None,
                Target::Monitors(names) => {
                    let names: Vec<_> = names.iter().map(String::as_str).collect();
                    Some(trf(
                        "Choosing for {monitors}",
                        &[("monitors", &names.join(", "))],
                    ))
                }
            };
            label.set_visible(text.is_some());
            label.set_text(&text.unwrap_or_default());
        }
    ));
    label
}

/// Search, favourites, folders and refresh.
fn toolbar(store: &Store, scanner: &Scanner) -> gtk::Box {
    let search = gtk::SearchEntry::builder()
        .placeholder_text(tr("Search by name or folder"))
        .hexpand(true)
        .build();
    search.connect_search_changed(glib::clone!(
        #[strong]
        store,
        move |search| {
            let query = search.text().to_string();
            store.update(|state| state.library.filter.query = query);
        }
    ));

    let favourites = gtk::ToggleButton::builder()
        .icon_name("starred-symbolic")
        .tooltip_text(tr("Show favourites only"))
        .build();
    favourites.connect_toggled(glib::clone!(
        #[strong]
        store,
        move |button| {
            let only = button.is_active();
            store.update(|state| state.library.filter.favourites_only = only);
        }
    ));

    let refresh = gtk::Button::builder()
        .icon_name("view-refresh-symbolic")
        .tooltip_text(tr("Look for new wallpapers"))
        .build();
    refresh.connect_clicked(glib::clone!(
        #[strong]
        scanner,
        move |_| scanner.refresh()
    ));
    store.subscribe(glib::clone!(
        #[weak]
        refresh,
        move |state| refresh.set_sensitive(!state.library.scanning)
    ));

    let toolbar = gtk::Box::builder()
        .spacing(6)
        .margin_top(6)
        .margin_bottom(6)
        .margin_start(6)
        .margin_end(6)
        .build();
    toolbar.append(&search);
    toolbar.append(&favourites);
    toolbar.append(&folders_button(store, scanner));
    toolbar.append(&refresh);
    toolbar
}

/// A menu listing the library folders, to add and remove them.
fn folders_button(store: &Store, scanner: &Scanner) -> gtk::MenuButton {
    let list = gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build();
    list.set_placeholder(Some(&gtk::Label::new(Some(tr("No folder")))));
    let add = gtk::Button::with_label(tr("Add folder…"));
    let content = gtk::Box::new(gtk::Orientation::Vertical, 12);
    content.set_width_request(320);
    content.append(&list);
    content.append(&add);
    let popover = gtk::Popover::builder().child(&content).build();

    add.connect_clicked(glib::clone!(
        #[strong]
        scanner,
        #[weak]
        popover,
        move |button| {
            let window = button.root().and_downcast::<gtk::Window>();
            popover.popdown();
            let dialog = gtk::FileDialog::builder()
                .title(tr("Add a wallpaper folder"))
                .build();
            let scanner = scanner.clone();
            dialog.select_folder(window.as_ref(), gio::Cancellable::NONE, move |folder| {
                // An error here means the user closed the dialog.
                if let Some(folder) = folder.ok().and_then(|folder| folder.path()) {
                    scanner.add_folder(folder);
                }
            });
        }
    ));

    let listed: RefCell<Option<Vec<PathBuf>>> = RefCell::default();
    store.subscribe(glib::clone!(
        #[weak]
        list,
        #[strong]
        scanner,
        move |state| {
            if listed.borrow().as_ref() == Some(&state.library.folders) {
                return;
            }
            listed.replace(Some(state.library.folders.clone()));
            list.remove_all();
            for folder in &state.library.folders {
                list.append(&folder_row(&scanner, folder.clone()));
            }
        }
    ));

    gtk::MenuButton::builder()
        .icon_name("folder-symbolic")
        .tooltip_text(tr("Folders"))
        .popover(&popover)
        .build()
}

fn folder_row(scanner: &Scanner, folder: PathBuf) -> adw::ActionRow {
    let row = adw::ActionRow::builder()
        .use_markup(false)
        .title(folder.display().to_string())
        .build();
    let remove = gtk::Button::builder()
        .icon_name("list-remove-symbolic")
        .tooltip_text(tr("Remove from the library; the files are kept"))
        .valign(gtk::Align::Center)
        .css_classes(["flat"])
        .build();
    let scanner = scanner.clone();
    remove.connect_clicked(move |_| scanner.remove_folder(&folder));
    row.add_suffix(&remove);
    row
}

/// The widgets of one tile. GTK reuses tiles while scrolling.
struct Tile {
    picture: gtk::Picture,
    icon: gtk::Image,
    star: gtk::Button,
    name: gtk::Label,
    details: gtk::Label,
}

/// Each tile's widgets, found again by the list item GTK hands back.
type Tiles = Rc<RefCell<Vec<(glib::WeakRef<gtk::ListItem>, Rc<Tile>)>>>;

fn factory(scanner: &Scanner, shown: &Rc<RefCell<Shown>>) -> gtk::SignalListItemFactory {
    let thumbnails = Thumbnails::default();
    let tiles = Tiles::default();
    let factory = gtk::SignalListItemFactory::new();

    factory.connect_setup(glib::clone!(
        #[strong]
        scanner,
        #[strong]
        shown,
        #[strong]
        tiles,
        move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let (widget, tile) = tile();
            tile.star.connect_clicked(glib::clone!(
                #[strong]
                scanner,
                #[strong]
                shown,
                #[weak]
                item,
                move |star| {
                    if let Some(wallpaper) = item.item().as_ref().and_then(wallpaper) {
                        let favourite = !shown.borrow().favourites.contains(&wallpaper.path);
                        mark(star, favourite);
                        scanner.set_favourite(wallpaper.path, favourite);
                    }
                }
            ));
            item.set_child(Some(&widget));
            tiles.borrow_mut().push((item.downgrade(), Rc::new(tile)));
        }
    ));

    factory.connect_bind(glib::clone!(
        #[strong]
        shown,
        #[strong]
        tiles,
        #[strong]
        thumbnails,
        move |_, item| {
            let Some(item) = item.downcast_ref::<gtk::ListItem>() else {
                return;
            };
            let (Some(tile), Some(wallpaper)) =
                (find(&tiles, item), item.item().as_ref().and_then(wallpaper))
            else {
                return;
            };
            tile.name.set_text(&wallpaper.name);
            tile.details.set_text(&details(&wallpaper));
            item.set_accessible_label(&wallpaper.name);
            tile.name
                .set_tooltip_text(Some(&wallpaper.path.display().to_string()));
            mark(
                &tile.star,
                shown.borrow().favourites.contains(&wallpaper.path),
            );
            tile.picture.set_paintable(None::<&adw::gdk::Paintable>);
            if wallpaper.format.is_video() {
                show_icon(&tile, Some("video-x-generic-symbolic"));
                return;
            }
            show_icon(&tile, Some("image-x-generic-symbolic"));
            let weak = Rc::downgrade(&tile);
            thumbnails.request((wallpaper.path, wallpaper.modified), move |texture| {
                let Some(tile) = weak.upgrade() else {
                    return;
                };
                tile.picture.set_paintable(texture.as_ref());
                show_icon(&tile, texture.is_none().then_some("image-missing-symbolic"));
            });
        }
    ));

    factory.connect_unbind(move |_, item| {
        let item = item.downcast_ref::<gtk::ListItem>();
        if let Some(wallpaper) = item
            .and_then(|item| item.item())
            .as_ref()
            .and_then(wallpaper)
        {
            thumbnails.forget(&(wallpaper.path, wallpaper.modified));
        }
    });

    factory.connect_teardown(move |_, item| {
        if let Some(item) = item.downcast_ref::<gtk::ListItem>() {
            tiles
                .borrow_mut()
                .retain(|(other, _)| other.upgrade().is_some_and(|other| &other != item));
        }
    });
    factory
}

fn find(tiles: &Tiles, item: &gtk::ListItem) -> Option<Rc<Tile>> {
    tiles
        .borrow()
        .iter()
        .find(|(other, _)| other.upgrade().as_ref() == Some(item))
        .map(|(_, tile)| Rc::clone(tile))
}

/// A filled star for a favourite, and what a click would do.
fn mark(star: &gtk::Button, favourite: bool) {
    let (icon, action) = if favourite {
        ("starred-symbolic", tr("Remove from favourites"))
    } else {
        ("non-starred-symbolic", tr("Add to favourites"))
    };
    star.set_icon_name(icon);
    star.set_tooltip_text(Some(action));
}

/// The icon stands in for a picture that is missing.
fn show_icon(tile: &Tile, icon: Option<&str>) {
    tile.icon.set_icon_name(icon);
    tile.icon.set_visible(icon.is_some());
}

fn details(wallpaper: &Wallpaper) -> String {
    let mut details = vec![wallpaper.format.label().to_owned()];
    if let Some((width, height)) = wallpaper.dimensions {
        details.push(format!("{width}×{height}"));
    }
    details.push(wallpaper.folder.clone());
    details.join(" · ")
}

fn tile() -> (gtk::Box, Tile) {
    let picture = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Cover)
        .build();
    let icon = gtk::Image::builder().pixel_size(48).build();
    // Not a toggle button: its pressed style drops the dark circle, and the
    // star would vanish on a light image.
    let star = gtk::Button::builder()
        .halign(gtk::Align::End)
        .valign(gtk::Align::Start)
        .margin_top(4)
        .margin_end(4)
        .css_classes(["osd", "circular"])
        .build();
    // Overlaid children do not count in the size, so every tile is the same
    // whatever the shape of its image.
    let frame = gtk::Box::builder()
        .width_request(TILE_WIDTH)
        .height_request(TILE_HEIGHT)
        .build();
    let overlay = gtk::Overlay::builder()
        .child(&frame)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["card"])
        .build();
    overlay.add_overlay(&picture);
    overlay.add_overlay(&icon);
    overlay.add_overlay(&star);

    let label = |classes: &[&str]| {
        gtk::Label::builder()
            .ellipsize(gtk::pango::EllipsizeMode::Middle)
            // Long names must not widen the tile.
            .max_width_chars(1)
            .hexpand(true)
            .css_classes(classes.to_vec())
            .build()
    };
    let name = label(&[]);
    let details = label(&["caption", "dim-label"]);

    let widget = gtk::Box::new(gtk::Orientation::Vertical, 4);
    widget.set_margin_top(6);
    widget.set_margin_bottom(6);
    widget.set_margin_start(6);
    widget.set_margin_end(6);
    widget.append(&overlay);
    widget.append(&name);
    widget.append(&details);
    let tile = Tile {
        picture,
        icon,
        star,
        name,
        details,
    };
    (widget, tile)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::testing::{Desktop, all, button, find, label, until};

    /// The view with its scanner, on screen.
    struct View {
        store: Store,
        scanner: Scanner,
        root: gtk::Box,
        opened: Rc<Cell<bool>>,
        _window: gtk::Window,
    }

    impl View {
        /// The library is the `Pictures` folder of the test's home.
        fn start(desktop: &Desktop) -> Self {
            desktop.file(
                "config/user-dirs.dirs",
                "XDG_PICTURES_DIR=\"$HOME/Pictures\"\n",
            );
            let store = Store::default();
            let scanner = Scanner::new(store.clone());
            let opened = Rc::new(Cell::new(false));
            let flag = Rc::clone(&opened);
            let root = build(&store, &scanner, move || flag.set(true));
            let window = desktop.show(&root);
            scanner.start();
            until("the library is scanned", || {
                store.read(|state| state.library.scanned && !state.library.scanning)
            });
            Self {
                store,
                scanner,
                root,
                opened,
                _window: window,
            }
        }

        fn page(&self) -> String {
            find(&self.root, |stack: &gtk::Stack| {
                stack.child_by_name("grid").is_some()
            })
            .unwrap()
            .visible_child_name()
            .unwrap()
            .into()
        }

        fn message(&self) -> String {
            let page = find(&self.root, |_: &adw::StatusPage| true).unwrap();
            page.title().into()
        }

        /// The names on the tiles on screen.
        fn names(&self) -> Vec<String> {
            let mut names: Vec<_> = all::<gtk::Label>(&self.grid())
                .into_iter()
                .filter(|label| label.is_mapped() && label.text().contains('.'))
                .filter(|label| !label.text().contains('·'))
                .map(|label| label.text().to_string())
                .collect();
            names.sort();
            names
        }

        fn grid(&self) -> gtk::GridView {
            find(&self.root, |_: &gtk::GridView| true).unwrap()
        }

        /// The widgets of the tile showing `name`.
        fn tile(&self, name: &str) -> gtk::Widget {
            label(&self.grid(), name).unwrap().parent().unwrap()
        }

        fn chosen(&self) -> Option<PathBuf> {
            self.store.read(|state| state.choice().wallpaper.clone())
        }

        fn selection(&self) -> gtk::SingleSelection {
            self.grid().model().and_downcast().unwrap()
        }
    }

    fn walls(desktop: &Desktop) {
        desktop.image("Pictures/lake.png");
        desktop.image("Pictures/city.png");
        desktop.file("Pictures/waves.mp4", "");
        desktop.file("Pictures/broken.png", "not an image");
    }

    #[test]
    fn each_wallpaper_has_a_tile_with_its_picture_or_an_icon() {
        let desktop = Desktop::start();
        walls(&desktop);

        let view = View::start(&desktop);

        assert_eq!(view.page(), "grid");
        until("the tiles are on screen", || view.names().len() == 4);
        let icon = |name| {
            let image = find(&view.tile(name), |image: &gtk::Image| {
                image.pixel_size() == 48
            })
            .unwrap();
            image
                .get_visible()
                .then(|| image.icon_name().unwrap().to_string())
        };
        until("the thumbnails are loaded", || {
            icon("lake.png").is_none()
                && icon("broken.png").as_deref() == Some("image-missing-symbolic")
        });
        assert_eq!(
            icon("waves.mp4").as_deref(),
            Some("video-x-generic-symbolic")
        );
        assert!(label(&view.tile("lake.png"), "PNG · 64×40 · Pictures").is_some());
    }

    #[test]
    fn a_search_narrows_the_grid_without_losing_the_choice() {
        let desktop = Desktop::start();
        walls(&desktop);
        let view = View::start(&desktop);
        until("the tiles are on screen", || view.names().len() == 4);
        view.selection().set_selected(0);
        let chosen = view.chosen();
        assert!(chosen.is_some());
        let search = find(&view.root, |_: &gtk::SearchEntry| true).unwrap();

        search.set_text("waves");
        until("only the video is left", || view.names() == ["waves.mp4"]);
        assert_eq!(view.chosen(), chosen);

        search.set_text("nothing");
        until("the page says so", || view.page() == "message");
        assert_eq!(view.message(), "No matching wallpapers");
    }

    #[test]
    fn a_favourite_is_saved_and_can_be_filtered_on() {
        let desktop = Desktop::start();
        walls(&desktop);
        let view = View::start(&desktop);
        until("the tiles are on screen", || view.names().len() == 4);

        button(&view.tile("city.png"), "Add to favourites").emit_clicked();
        button(&view.root, "Show favourites only")
            .downcast::<gtk::ToggleButton>()
            .unwrap()
            .set_active(true);

        until("only the favourite is left", || {
            view.names() == ["city.png"]
        });
        let saved = desktop.home().join("config/wallr-ui/library.json");
        until("the favourite is saved", || {
            std::fs::read_to_string(&saved).is_ok_and(|content| content.contains("city.png"))
        });

        button(&view.tile("city.png"), "Remove from favourites").emit_clicked();

        until("nothing is left", || view.page() == "message");
    }

    #[test]
    fn choosing_a_tile_edits_the_draft_and_activating_it_opens_the_preview() {
        let desktop = Desktop::start();
        walls(&desktop);
        let view = View::start(&desktop);
        until("the tiles are on screen", || view.names().len() == 4);

        view.selection().set_selected(1);
        assert!(!view.opened.get());
        let first = view.chosen();
        view.grid().emit_by_name::<()>("activate", &[&2_u32]);

        assert!(view.opened.get());
        assert_ne!(view.chosen(), first);
    }

    #[test]
    fn the_highlight_follows_the_draft() {
        let desktop = Desktop::start();
        walls(&desktop);
        let view = View::start(&desktop);
        let city = desktop.home().join("Pictures/city.png");

        view.store.update(|state| {
            state.edit(|choice| choice.wallpaper = Some(city.clone()));
        });
        let selected = view.selection().selected_item();
        assert_eq!(
            selected.and_then(|item| wallpaper(&item)).unwrap().path,
            city
        );

        view.store
            .update(|state| state.edit(|choice| choice.wallpaper = None));
        assert_eq!(view.selection().selected(), gtk::INVALID_LIST_POSITION);
    }

    #[test]
    fn the_view_names_the_monitors_a_click_changes() {
        let desktop = Desktop::start();
        let view = View::start(&desktop);

        view.store
            .update(|state| state.select_monitor("DP-2", true));

        assert!(label(&view.root, "Choosing for DP-2").is_some());
    }

    #[test]
    fn a_refresh_lists_new_files() {
        let desktop = Desktop::start();
        desktop.image("Pictures/lake.png");
        let view = View::start(&desktop);

        desktop.image("Pictures/new.png");
        button(&view.root, "Look for new wallpapers").emit_clicked();

        until("the new file is listed", || {
            view.names() == ["lake.png", "new.png"]
        });
    }

    #[test]
    fn folders_can_be_removed_until_the_page_asks_for_one() {
        let desktop = Desktop::start();
        desktop.image("Pictures/lake.png");
        let view = View::start(&desktop);

        button(&view.root, "Remove from the library; the files are kept").emit_clicked();

        until("no folder is left", || {
            view.page() == "message" && view.message() == "No wallpaper folder"
        });
        assert!(all::<adw::ActionRow>(&view.root).is_empty());
    }

    #[test]
    fn an_empty_folder_says_so() {
        let desktop = Desktop::start();
        desktop.file("Pictures/notes.txt", "");

        let view = View::start(&desktop);

        assert_eq!(view.message(), "No wallpapers found");
    }

    #[test]
    fn an_unreadable_folder_is_explained() {
        let desktop = Desktop::start();
        desktop.image("Pictures/lake.png");
        let view = View::start(&desktop);
        let banner = find(&view.root, |_: &adw::Banner| true).unwrap();
        assert!(!banner.is_revealed());

        // Beside a readable folder, a banner reports it.
        view.scanner.add_folder(desktop.home().join("gone"));
        until("the banner reports it", || banner.is_revealed());
        assert!(banner.title().contains("gone"));

        // Alone, the whole page does.
        view.scanner.remove_folder(&desktop.home().join("Pictures"));
        until("the page reports it", || {
            view.page() == "message" && view.message() == "Cannot read the wallpaper folder"
        });
        assert!(!banner.is_revealed());
    }
}
