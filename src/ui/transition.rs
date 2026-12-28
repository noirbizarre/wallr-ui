//! The transition section of the Preview view.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use adw::{gio, glib, gtk};

use super::previewer::transmit;
use super::store::Store;
use crate::i18n::{noop, tr};
use crate::state::{
    AppState, BUILT_IN, CUSTOM_TRANSITIONS_SINCE, Direction, Easing, MAX_DURATION_MS, Parameter,
    Playback, Transition,
};
use crate::{config, wallr};

const UNSAVED: &str = noop("Not saved: wallr's configuration has no transition setting");

pub(super) fn build(store: &Store) -> adw::PreferencesGroup {
    // Set while the controls show the draft, which is not an edit.
    let syncing = Rc::new(Cell::new(false));
    let section = adw::ExpanderRow::builder()
        .title(tr("Transition"))
        .subtitle(tr(UNSAVED))
        .build();

    let effect = adw::ComboRow::builder()
        .title(tr("Effect"))
        .model(&gtk::StringList::new(&[]))
        .build();
    effect.connect_selected_notify(edit(store, &syncing, |row: &adw::ComboRow, store| {
        let selected = row.selected() as usize;
        let name = BUILT_IN.get(selected).map_or_else(
            || {
                let custom = selected.checked_sub(BUILT_IN.len());
                store.read(|state| custom.and_then(|i| state.custom_transitions.get(i).cloned()))
            },
            |&(name, _)| Some(name.to_owned()),
        );
        if let Some(name) = name {
            change(store, |transition| transition.name.clone_from(&name));
        }
    }));
    section.add_row(&effect);

    let duration = adw::SpinRow::with_range(0.0, MAX_DURATION_MS.into(), 100.0);
    duration.set_title(tr("Duration"));
    duration.set_subtitle(tr("In milliseconds"));
    duration.set_widget_name("duration");
    duration.connect_value_notify(edit(store, &syncing, |row: &adw::SpinRow, store| {
        let value = row.value() as u32;
        change(store, |transition| transition.duration_ms = value);
    }));
    section.add_row(&duration);

    let easing = adw::ComboRow::builder()
        .title(tr("Easing"))
        .model(&gtk::StringList::new(
            &Easing::ALL.map(|easing| tr(easing.label())),
        ))
        .build();
    easing.connect_selected_notify(edit(store, &syncing, |row: &adw::ComboRow, store| {
        if let Some(&value) = Easing::ALL.get(row.selected() as usize) {
            change(store, |transition| transition.easing = value);
        }
    }));
    section.add_row(&easing);

    let direction = adw::ComboRow::builder()
        .title(tr("Direction"))
        .model(&gtk::StringList::new(
            &Direction::ALL.map(|direction| tr(direction.label())),
        ))
        .build();
    direction.connect_selected_notify(edit(store, &syncing, |row: &adw::ComboRow, store| {
        if let Some(&value) = Direction::ALL.get(row.selected() as usize) {
            change(store, |transition| transition.direction = value);
        }
    }));
    section.add_row(&direction);

    let parameters = Parameter::ALL.map(|parameter| {
        let (min, max) = parameter.range();
        // Below the range: the angle has no default, so it needs a way to be
        // unset.
        let low = parameter.default().map_or(-1.0, |_| min);
        let (step, digits) = match parameter {
            Parameter::Angle => (5.0, 0),
            Parameter::Softness | Parameter::Amplitude => (0.005, 3),
            _ => (0.1, 2),
        };
        let row = adw::SpinRow::with_range(low, max, step);
        row.set_digits(digits);
        row.set_title(tr(parameter.label()));
        row.set_widget_name(parameter.label());
        if parameter == Parameter::Angle {
            row.set_subtitle(tr("In degrees. -1 uses the direction or the origin"));
        }
        row.connect_value_notify(edit(store, &syncing, move |row: &adw::SpinRow, store| {
            let value = Some(row.value()).filter(|&value| value >= min);
            change(store, |transition| transition.set(parameter, value));
        }));
        section.add_row(&row);
        (parameter, row)
    });

    let play = gtk::Button::builder()
        .label(tr("Play transition"))
        .valign(gtk::Align::Center)
        .build();
    play.connect_clicked(glib::clone!(
        #[strong]
        store,
        move |_| self::play(&store)
    ));
    let play_row = adw::ActionRow::builder()
        .title(tr("Try on the monitors"))
        .subtitle(tr(
            "The monitors turn black, then play it. This runs your hooks.",
        ))
        .build();
    play_row.add_suffix(&play);
    section.add_row(&play_row);

    // Read again when opened, so that a shader added meanwhile is listed.
    section.connect_expanded_notify(glib::clone!(
        #[strong]
        store,
        move |section| {
            if section.is_expanded() {
                load(&store);
            }
        }
    ));

    let group = adw::PreferencesGroup::new();
    group.add(&section);
    store.subscribe(glib::clone!(
        #[weak]
        effect,
        #[weak]
        duration,
        #[weak]
        easing,
        #[weak]
        direction,
        #[weak]
        play,
        move |state| {
            let transition = &state.workflow.draft().transition;
            syncing.set(true);
            list(&effect, state);
            duration.set_value(transition.duration_ms.into());
            if let Some(i) = Easing::ALL.iter().position(|&e| e == transition.easing) {
                easing.set_selected(i as u32);
            }
            easing.set_visible(transition.has_easing());
            if let Some(i) = Direction::ALL
                .iter()
                .position(|&d| d == transition.direction)
            {
                direction.set_selected(i as u32);
            }
            direction.set_visible(transition.has_direction());
            for (parameter, row) in &parameters {
                row.set_visible(transition.parameters().contains(parameter));
                let value = transition.value(*parameter).or(parameter.default());
                row.set_value(value.unwrap_or(-1.0));
            }
            syncing.set(false);
            play.set_sensitive(state.can_replay());
            play_row.set_subtitle(if state.daemon.playback == Some(Playback::Paused) {
                tr("Resume playback to try it.")
            } else {
                tr("The monitors turn black, then play it. This runs your hooks.")
            });
        }
    ));
    load(store);
    group
}

/// A signal handler that ignores the changes made while showing the draft.
fn edit<W>(
    store: &Store,
    syncing: &Rc<Cell<bool>>,
    apply: impl Fn(&W, &Store) + 'static,
) -> impl Fn(&W) + 'static {
    let store = store.clone();
    let syncing = Rc::clone(syncing);
    move |widget| {
        if !syncing.get() {
            apply(widget, &store);
        }
    }
}

fn change(store: &Store, change: impl FnOnce(&mut Transition)) {
    store.update(|state| {
        state.workflow.edit(|draft| change(&mut draft.transition));
    });
}

/// Show the transitions that the daemon can play, and select the draft's.
fn list(effect: &adw::ComboRow, state: &AppState) {
    let supported = state
        .daemon
        .version
        .is_none_or(|v| v >= CUSTOM_TRANSITIONS_SINCE);
    let custom = state.custom_transitions.iter().filter(|_| supported);
    let names: Vec<_> = BUILT_IN
        .iter()
        .map(|&(name, label)| (name, tr(label)))
        .chain(custom.map(|name| (name.as_str(), name.as_str())))
        .collect();
    let labels: Vec<_> = names.iter().map(|&(_, label)| label).collect();
    let Some(model) = effect.model().and_downcast::<gtk::StringList>() else {
        return;
    };
    let shown: Vec<_> = (0..model.n_items())
        .filter_map(|i| model.string(i))
        .collect();
    if shown != labels {
        model.splice(0, model.n_items(), &labels);
    }
    let chosen = &state.workflow.draft().transition.name;
    match names.iter().position(|&(name, _)| name == chosen) {
        Some(i) => effect.set_selected(i as u32),
        None => effect.set_selected(gtk::INVALID_LIST_POSITION),
    }
}

fn load(store: &Store) {
    let store = store.clone();
    glib::spawn_future_local(async move {
        let names =
            gio::spawn_blocking(|| config::custom_transitions(&|name| std::env::var_os(name)));
        if let Ok(names) = names.await {
            store.update(|state| state.custom_transitions = names);
        }
    });
}

/// Play the draft's transition on the targeted monitors.
fn play(store: &Store) {
    let read_previous = store.read(AppState::reads_previous);
    let mut sent = None;
    store.update(|state| sent = state.begin_replay());
    let Some(requests) = sent else {
        return;
    };
    let store = store.clone();
    glib::spawn_future_local(async move {
        transmit(
            &store,
            move || wallr::send(&requests, read_previous),
            |_| {},
        )
        .await;
    });
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::state::Connection;
    use crate::testing::{Desktop, button, find, until};

    fn spin(view: &adw::PreferencesGroup, name: &str) -> adw::SpinRow {
        find(view, |row: &adw::SpinRow| row.widget_name() == name).unwrap()
    }

    fn combo(view: &adw::PreferencesGroup, title: &str) -> adw::ComboRow {
        find(view, |row: &adw::ComboRow| row.title() == title).unwrap()
    }

    fn draft(store: &Store) -> Transition {
        store.read(|state| state.workflow.draft().transition.clone())
    }

    #[test]
    fn only_the_settings_of_the_chosen_effect_are_offered() {
        let _desktop = Desktop::start();
        let store = Store::default();
        let view = build(&store);
        assert!(!combo(&view, "Direction").get_visible());

        // Wipe.
        combo(&view, "Effect").set_selected(1);

        assert_eq!(draft(&store).name, "wipe");
        assert!(combo(&view, "Direction").get_visible());
        assert!(spin(&view, "Edge softness").get_visible());
        assert!(!spin(&view, "Intensity").get_visible());
        spin(&view, "Angle").set_value(45.0);
        assert_eq!(draft(&store).value(Parameter::Angle), Some(45.0));
        spin(&view, "Angle").set_value(-1.0);
        assert_eq!(draft(&store).value(Parameter::Angle), None);
        spin(&view, "duration").set_value(900.0);
        assert_eq!(draft(&store).duration_ms, 900);
    }

    #[test]
    fn the_shaders_of_the_effects_folder_are_offered() {
        let desktop = Desktop::start();
        desktop.file("config/wallr/effects/aurora.wgsl", "");
        let store = Store::default();
        let view = build(&store);
        until("the shaders are listed", || {
            store.read(|state| !state.custom_transitions.is_empty())
        });

        combo(&view, "Effect").set_selected(BUILT_IN.len() as u32);

        assert_eq!(draft(&store).name, "aurora");
        assert!(!combo(&view, "Easing").get_visible());
    }

    #[test]
    fn playing_blanks_the_monitor_and_sends_the_transition() {
        let desktop = Desktop::start();
        let daemon = desktop.wallr();
        let store = Store::default();
        let view = build(&store);
        store.update(|state| {
            state.connection = Connection::Reachable;
            state.edit(|choice| choice.wallpaper = Some("/walls/a.png".into()));
        });
        combo(&view, "Effect").set_selected(1);

        button(&view, "Play transition").emit_clicked();

        until("the transition is sent", || {
            store.read(|state| state.preview.running().is_none())
        });
        let previews = daemon.previews();
        assert_eq!(previews.len(), 1);
        assert!(
            previews[0].contains(r#""effect":{"wipe""#),
            "{}",
            previews[0]
        );
    }
}
