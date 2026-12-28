//! The monitors to choose for, with what each one displays.

use std::cell::{Cell, RefCell};
use std::collections::BTreeSet;
use std::path::Path;
use std::rc::Rc;

use adw::prelude::*;
use adw::{gdk, glib, gtk};

use super::store::Store;
use crate::i18n::{tr, trf};
use crate::state::{AppState, Target};

/// One row of the list, `None` being all monitors.
struct Row {
    monitor: Option<String>,
    row: adw::ActionRow,
    check: gtk::CheckButton,
}

/// Hidden while no monitor is known.
pub(super) fn build(store: &Store) -> adw::PreferencesGroup {
    let group = adw::PreferencesGroup::builder()
        .title(tr("Monitors"))
        .build();
    group.set_margin_top(12);
    group.set_margin_start(12);
    group.set_margin_end(12);
    let rows: Rc<RefCell<Vec<Row>>> = Rc::default();
    // Set while the view ticks the boxes itself, which is not a choice of the
    // user.
    let syncing = Rc::new(Cell::new(false));
    let weak = store.downgrade();
    store.subscribe(glib::clone!(
        #[weak]
        group,
        move |state| {
            let listed = listed(state);
            group.set_visible(!listed.is_empty());
            syncing.set(true);
            let mut rows = rows.borrow_mut();
            // Rebuilt only when the list changes, so that the rows keep the
            // keyboard focus.
            let unchanged = rows
                .iter()
                .filter_map(|row| row.monitor.as_ref())
                .eq(listed.iter());
            if !unchanged || rows.is_empty() {
                for row in rows.drain(..) {
                    group.remove(&row.row);
                }
                let monitors = listed.iter().cloned().map(Some);
                for monitor in std::iter::once(None).chain(monitors) {
                    let row = row(&weak, &syncing, monitor);
                    group.add(&row.row);
                    rows.push(row);
                }
            }
            for row in rows.iter() {
                show(row, state);
            }
            syncing.set(false);
        }
    ));
    group
}

/// The connected monitors, and the others the user has selected or chosen a
/// wallpaper for: unplugging one must not lose that.
fn listed(state: &AppState) -> BTreeSet<String> {
    let mut names: BTreeSet<_> = state.monitors.iter().map(|m| m.name.clone()).collect();
    names.extend(state.workflow.draft().monitors.keys().cloned());
    if let Target::Monitors(selected) = &state.target {
        names.extend(selected.iter().cloned());
    }
    names
}

fn row(store: &super::store::WeakStore, syncing: &Rc<Cell<bool>>, monitor: Option<String>) -> Row {
    let check = gtk::CheckButton::new();
    let row = adw::ActionRow::builder()
        // Monitor models and file names must not be parsed as markup.
        .use_markup(false)
        .activatable_widget(&check)
        .build();
    row.add_prefix(&check);
    let store = store.clone();
    let syncing = Rc::clone(syncing);
    let name = monitor.clone();
    check.connect_toggled(move |check| {
        let Some(store) = store.upgrade() else {
            return;
        };
        if syncing.get() {
            return;
        }
        let selected = check.is_active();
        match &name {
            Some(name) => store.update(|state| state.select_monitor(name, selected)),
            None => store.update(|state| state.target = Target::AllMonitors),
        }
        // Unticking "All monitors" changes nothing, so no listener ticks it
        // again.
        if name.is_none() && !selected {
            syncing.set(true);
            check.set_active(true);
            syncing.set(false);
        }
    });
    Row {
        monitor,
        row,
        check,
    }
}

fn show(row: &Row, state: &AppState) {
    let Some(name) = &row.monitor else {
        row.row.set_title(tr("All monitors"));
        row.check.set_active(state.target == Target::AllMonitors);
        return;
    };
    row.check.set_active(match &state.target {
        Target::AllMonitors => false,
        Target::Monitors(names) => names.contains(name),
    });
    row.row.set_title(&match hardware(name) {
        Some(hardware) => format!("{name} · {hardware}"),
        None => name.clone(),
    });
    row.row.set_subtitle(&describe(state, name));
}

/// The size, and what the monitor displays and is to display.
fn describe(state: &AppState, name: &str) -> String {
    let file = |path: &Path| {
        let name = path.file_name().unwrap_or(path.as_os_str());
        name.to_string_lossy().into_owned()
    };
    let monitor = state.monitors.iter().find(|monitor| monitor.name == name);
    let mut parts = Vec::new();
    match monitor {
        Some(monitor) => {
            parts.push(format!("{}×{}", monitor.width, monitor.height));
            // wallr does not report what a monitor displays.
            if let Some(last) = &monitor.last_wallpaper {
                parts.push(trf("Last recorded: {file}", &[("file", &file(last))]));
            }
        }
        None => parts.push(tr("Not connected").into()),
    }
    if let Some(chosen) = &state.workflow.draft().on(name).wallpaper {
        parts.push(trf("Chosen: {file}", &[("file", &file(chosen))]));
    }
    parts.join(" · ")
}

/// The make and model, which wallr does not report. GTK names the monitors by
/// the same connectors.
fn hardware(connector: &str) -> Option<String> {
    let monitors = gdk::Display::default()?.monitors();
    let monitor = (0..monitors.n_items())
        .filter_map(|index| monitors.item(index).and_downcast::<gdk::Monitor>())
        .find(|monitor| monitor.connector().is_some_and(|name| name == connector))?;
    let parts: Vec<_> = [monitor.manufacturer(), monitor.model()]
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .map(String::from)
        .collect();
    (!parts.is_empty()).then(|| parts.join(" "))
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::state::{Monitor, Playback, Report};
    use crate::testing::{Desktop, all, find};

    fn report(names: &[&str]) -> Report {
        Report {
            playback: Playback::Running,
            warning: None,
            version: None,
            monitors: Some(
                names
                    .iter()
                    .map(|name| Monitor {
                        name: (*name).to_owned(),
                        width: 1920,
                        height: 1080,
                        last_wallpaper: Some("/walls/old.png".into()),
                    })
                    .collect(),
            ),
        }
    }

    fn check(group: &adw::PreferencesGroup, title: &str) -> gtk::CheckButton {
        let row = find(group, |row: &adw::ActionRow| row.title() == title).unwrap();
        find(&row, |_: &gtk::CheckButton| true).unwrap()
    }

    fn subtitle(group: &adw::PreferencesGroup, title: &str) -> String {
        let row = find(group, |row: &adw::ActionRow| row.title() == title).unwrap();
        row.subtitle().unwrap().into()
    }

    fn target(store: &Store) -> Target {
        store.read(|state| state.target.clone())
    }

    #[test]
    fn the_monitors_are_listed_once_the_daemon_names_them() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let group = build(&store);
        assert!(!group.get_visible());

        store.update(|state| state.daemon_answered(report(&["DP-1", "DP-2"])));

        assert!(group.get_visible());
        assert_eq!(all::<adw::ActionRow>(&group).len(), 3);
        assert_eq!(
            subtitle(&group, "DP-1"),
            "1920×1080 · Last recorded: old.png"
        );
        assert!(check(&group, "All monitors").is_active());
    }

    #[test]
    fn ticking_monitors_targets_them() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let group = build(&store);
        store.update(|state| state.daemon_answered(report(&["DP-1", "DP-2"])));

        check(&group, "DP-2").set_active(true);

        assert_eq!(target(&store), Target::Monitors(["DP-2".into()].into()));
        assert!(!check(&group, "All monitors").is_active());

        check(&group, "DP-2").set_active(false);

        assert_eq!(target(&store), Target::AllMonitors);
        assert!(check(&group, "All monitors").is_active());
    }

    #[test]
    fn all_monitors_stays_ticked_when_clicked_again() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let group = build(&store);
        store.update(|state| state.daemon_answered(report(&["DP-1"])));

        check(&group, "All monitors").set_active(false);

        assert!(check(&group, "All monitors").is_active());
    }

    #[test]
    fn a_selected_monitor_that_is_unplugged_stays_listed() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let group = build(&store);
        store.update(|state| state.daemon_answered(report(&["DP-1", "DP-2"])));
        check(&group, "DP-2").set_active(true);

        store.update(|state| state.daemon_answered(report(&["DP-1"])));

        assert_eq!(subtitle(&group, "DP-2"), "Not connected");
        assert!(check(&group, "DP-2").is_active());
    }
}
