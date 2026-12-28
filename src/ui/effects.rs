//! The image effects section of the Preview view.

use std::cell::Cell;
use std::rc::Rc;

use adw::prelude::*;
use adw::{gio, glib, gtk};

use super::problem;
use super::store::Store;
use crate::config;
use crate::i18n::{noop, tr, trf};
use crate::state::{ImageEffect, Problem};

const ABOUT: &str = noop("All monitors. Displayed after Save");

pub(super) fn build(store: &Store) -> adw::PreferencesGroup {
    // Set while the sliders show the draft, which is not an edit.
    let syncing = Rc::new(Cell::new(false));
    let section = adw::ExpanderRow::builder()
        .title(tr("Image effects"))
        // The reason a file cannot be read holds its path.
        .use_markup(false)
        .subtitle(tr(ABOUT))
        .build();

    let sliders = ImageEffect::ALL.map(|effect| {
        let (min, max) = effect.range();
        let step = if effect == ImageEffect::Blur {
            0.5
        } else {
            0.05
        };
        let scale = gtk::Scale::with_range(gtk::Orientation::Horizontal, min, max, step);
        scale.set_digits(2);
        scale.set_draw_value(true);
        scale.set_width_request(200);
        scale.set_widget_name(effect.key());
        scale.connect_value_changed(glib::clone!(
            #[strong]
            store,
            #[strong]
            syncing,
            move |scale| {
                if !syncing.get() {
                    let value = scale.value();
                    store.update(|state| state.effects.set(effect, value));
                }
            }
        ));
        let row = adw::ActionRow::builder().title(tr(effect.label())).build();
        row.add_suffix(&scale);
        section.add_row(&row);
        (effect, scale)
    });

    let reset = gtk::Button::builder()
        .label(tr("Reset"))
        .valign(gtk::Align::Center)
        .build();
    reset.connect_clicked(glib::clone!(
        #[strong]
        store,
        move |_| store.update(|state| state.effects.reset())
    ));
    let reset_row = adw::ActionRow::builder()
        .title(tr("Remove all effects"))
        .build();
    reset_row.add_suffix(&reset);
    section.add_row(&reset_row);

    // Read again when opened, so that changes made to the file are shown.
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
        section,
        #[weak]
        reset,
        move |state| {
            let effects = &state.effects;
            syncing.set(true);
            for (effect, scale) in &sliders {
                scale.set_value(effects.draft().get(*effect));
                scale.set_sensitive(effects.loaded);
            }
            syncing.set(false);
            reset.set_sensitive(effects.loaded);
            match &effects.problem {
                Some(problem) => {
                    section.set_subtitle(&trf(
                        "{reason}. {help}",
                        &[("reason", &problem.reason), ("help", &problem.help)],
                    ));
                }
                None => section.set_subtitle(tr(ABOUT)),
            }
        }
    ));
    load(store);
    group
}

/// Show what wallr's file holds.
fn load(store: &Store) {
    let store = store.clone();
    glib::spawn_future_local(async move {
        let read = gio::spawn_blocking(|| config::image_effects(&|name| std::env::var_os(name)));
        let read = read.await;
        store.update(|state| match read {
            Ok(Ok(values)) => state.effects.load(values),
            Ok(Err(error)) => {
                state.effects.loaded = false;
                state.effects.problem = Some(problem(&error));
            }
            Err(_) => {
                state.effects.problem = Some(Problem {
                    reason: tr("Reading the image effects crashed").into(),
                    help: tr("Report the problem.").into(),
                });
            }
        });
    });
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::*;
    use crate::testing::{Desktop, button, find, until};

    fn slider(view: &adw::PreferencesGroup, key: &str) -> gtk::Scale {
        find(view, |scale: &gtk::Scale| scale.widget_name() == key).unwrap()
    }

    #[test]
    fn the_sliders_start_from_the_file_and_edit_the_draft() {
        let desktop = Desktop::start();
        desktop.file("config/wallr/config.yaml", "effects:\n  blur: 3\n");
        let store = Store::default();
        let view = build(&store);
        until("the file is read", || {
            store.read(|state| state.effects.loaded)
        });
        assert_eq!(slider(&view, "blur").value(), 3.0);

        slider(&view, "sepia").set_value(0.5);

        assert_eq!(
            store.read(|state| state.effects.changes()),
            [(ImageEffect::Sepia, 0.5)]
        );
        button(&view, "Reset").emit_clicked();
        assert_eq!(slider(&view, "blur").value(), 0.0);
    }

    #[test]
    fn an_unreadable_file_leaves_the_sliders_disabled() {
        let desktop = Desktop::start();
        desktop.file("config/wallr/config.yaml", "effects: [unclosed\n");
        let store = Store::default();
        let view = build(&store);

        until("the failure is shown", || {
            store.read(|state| state.effects.problem.is_some())
        });

        assert!(!slider(&view, "blur").is_sensitive());
    }
}
