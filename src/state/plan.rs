//! Which requests change the monitors from what they were sent to what is
//! wanted.
//!
//! wallr runs the user's hooks for every request, so only the monitors that
//! change are named, and one request covers them all when it can.

use std::collections::BTreeSet;

use super::daemon::Monitor;
use super::preview::Displayed;
use super::settings::{Choice, Settings};
use super::transition::Transition;

/// One wallpaper for wallr to display.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Request {
    /// `None` for every monitor.
    pub(crate) monitor: Option<String>,
    pub(crate) choice: Choice,
    /// Whether wallr generates the theme from this wallpaper.
    pub(crate) theme: bool,
    pub(crate) transition: Transition,
    /// Whether the monitor is blanked first, so that the transition can be
    /// seen: wallr plays it from what is displayed, which may be the same
    /// wallpaper.
    pub(crate) blank: bool,
}

impl Request {
    pub(crate) fn new(monitor: Option<&str>, choice: &Choice) -> Self {
        Self {
            monitor: monitor.map(str::to_owned),
            choice: choice.clone(),
            theme: false,
            transition: Transition::default(),
            blank: false,
        }
    }
}

/// The requests that bring the monitors to `draft`. A monitor is sent its
/// choice when it differs from any of `baselines`.
///
/// `connected` is empty while wallr has not listed the monitors.
pub(crate) fn changes(
    draft: &Settings,
    baselines: &[&Settings],
    connected: &[Monitor],
) -> Vec<Request> {
    play(&draft.transition, targets(draft, baselines, connected))
}

fn play(transition: &Transition, mut requests: Vec<Request>) -> Vec<Request> {
    for request in &mut requests {
        request.transition = transition.clone();
    }
    requests
}

fn targets(draft: &Settings, baselines: &[&Settings], connected: &[Monitor]) -> Vec<Request> {
    let differs = |name: &str| {
        let wanted = draft.on(name);
        wanted.wallpaper.is_some() && baselines.iter().any(|sent| sent.on(name) != wanted)
    };
    if connected.is_empty() {
        let for_all =
            draft.all.wallpaper.is_some() && baselines.iter().any(|sent| sent.all != draft.all);
        let names: BTreeSet<_> = draft
            .monitors
            .keys()
            .chain(baselines.iter().flat_map(|sent| sent.monitors.keys()))
            .collect();
        let named = names
            .into_iter()
            // A request for every monitor replaces those of each monitor, so
            // they have to be sent again after it.
            .filter(|name| {
                if for_all {
                    draft.monitors.contains_key(*name) && draft.on(name).wallpaper.is_some()
                } else {
                    differs(name)
                }
            })
            .map(|name| Request::new(Some(name), draft.on(name)));
        let all = for_all.then(|| Request::new(None, &draft.all));
        return all.into_iter().chain(named).collect();
    }
    let changed: Vec<_> = connected
        .iter()
        .filter(|monitor| differs(&monitor.name))
        .collect();
    let together = changed.len() == connected.len()
        && changed
            .iter()
            .all(|monitor| *draft.on(&monitor.name) == draft.all);
    if together {
        return vec![Request::new(None, &draft.all)];
    }
    changed
        .into_iter()
        .map(|monitor| Request::new(Some(&monitor.name), draft.on(&monitor.name)))
        .collect()
}

/// The requests that bring the `touched` monitors back to their `applied`
/// choice, else to what they displayed `previous`ly. `None` when neither is
/// known for any of them.
pub(crate) fn restore(
    applied: Option<&Settings>,
    previous: Option<&Displayed>,
    touched: &BTreeSet<Option<String>>,
    connected: &[Monitor],
) -> Option<Vec<Request>> {
    let transition = applied.map(|settings| settings.transition.clone());
    restored(applied, previous, touched, connected)
        .map(|requests| play(&transition.unwrap_or_default(), requests))
}

fn restored(
    applied: Option<&Settings>,
    previous: Option<&Displayed>,
    touched: &BTreeSet<Option<String>>,
    connected: &[Monitor],
) -> Option<Vec<Request>> {
    let every = touched.contains(&None);
    let recorded = |name: &str| {
        let (_, path) = previous?.iter().find(|(monitor, _)| monitor == name)?;
        // The history holds no scaling mode or frame rate.
        Some(Choice {
            wallpaper: Some(path.clone()),
            ..Choice::default()
        })
    };
    let applied_on = |name: &str| {
        applied
            .map(|settings| settings.on(name))
            .filter(|choice| choice.wallpaper.is_some())
    };
    let for_all = applied
        .map(|settings| &settings.all)
        .filter(|choice| every && choice.wallpaper.is_some());

    // wallr refuses a monitor that is gone. An empty list means the monitors
    // are not known, not that there are none.
    let names: BTreeSet<String> = if connected.is_empty() {
        touched
            .iter()
            .flatten()
            .cloned()
            .chain(
                applied
                    .iter()
                    .flat_map(|settings| settings.monitors.keys().cloned()),
            )
            // A preview for every monitor may have changed any of them, and the
            // history names them.
            .chain(
                previous
                    .into_iter()
                    .flatten()
                    .filter(|_| every)
                    .map(|(name, _)| name.clone()),
            )
            .collect()
    } else {
        connected
            .iter()
            .map(|monitor| monitor.name.clone())
            .filter(|name| every || touched.contains(&Some(name.clone())))
            .collect()
    };
    let mut requests: Vec<_> = names
        .iter()
        .filter_map(|name| {
            let choice = applied_on(name).cloned().or_else(|| recorded(name))?;
            Some(Request::new(Some(name), &choice))
        })
        .collect();

    if connected.is_empty() {
        // Before the monitors are listed, the history is all that names them.
        if every && for_all.is_none() && requests.is_empty() {
            return None;
        }
        if let Some(choice) = for_all {
            requests.insert(0, Request::new(None, choice));
        }
    } else if let Some(choice) = for_all
        && requests.len() == connected.len()
        && requests.iter().all(|request| request.choice == *choice)
    {
        return Some(vec![Request::new(None, choice)]);
    }
    // An empty list with no monitor to restore is a success: they are gone.
    let unknown = requests.is_empty() && (connected.is_empty() || !names.is_empty());
    (!unknown).then_some(requests)
}

#[cfg(test)]
mod tests {
    use pretty_assertions::assert_eq;

    use super::super::settings::Target;
    use super::*;

    fn monitors(names: &[&str]) -> Vec<Monitor> {
        names
            .iter()
            .map(|name| Monitor {
                name: (*name).to_owned(),
                width: 1920,
                height: 1080,
                last_wallpaper: None,
            })
            .collect()
    }

    fn choice(name: &str) -> Choice {
        Choice {
            wallpaper: Some(name.into()),
            ..Choice::default()
        }
    }

    /// `a.png` everywhere, except `b.png` on DP-2.
    fn mixed() -> Settings {
        let mut settings = Settings {
            all: choice("a.png"),
            ..Settings::default()
        };
        settings.edit(&Target::Monitors(["DP-2".to_owned()].into()), |c| {
            c.wallpaper = Some("b.png".into());
        });
        settings
    }

    #[test]
    fn one_request_covers_monitors_that_change_alike() {
        let draft = Settings {
            all: choice("a.png"),
            ..Settings::default()
        };

        let requests = changes(
            &draft,
            &[&Settings::default()],
            &monitors(&["DP-1", "DP-2"]),
        );

        assert_eq!(requests, [Request::new(None, &choice("a.png"))]);
    }

    #[test]
    fn only_the_monitors_that_change_are_sent_their_choice() {
        let sent = Settings {
            all: choice("a.png"),
            ..Settings::default()
        };

        let requests = changes(&mixed(), &[&sent], &monitors(&["DP-1", "DP-2"]));

        assert_eq!(requests, [Request::new(Some("DP-2"), &choice("b.png"))]);
    }

    #[test]
    fn a_monitor_that_is_not_connected_is_skipped() {
        let requests = changes(&mixed(), &[&Settings::default()], &monitors(&["DP-1"]));

        assert_eq!(requests, [Request::new(None, &choice("a.png"))]);
    }

    #[test]
    fn unlisted_monitors_are_sent_after_the_request_for_all() {
        let requests = changes(&mixed(), &[&Settings::default()], &[]);

        assert_eq!(
            requests,
            [
                Request::new(None, &choice("a.png")),
                Request::new(Some("DP-2"), &choice("b.png")),
            ]
        );
    }

    #[test]
    fn each_monitor_is_restored_to_what_was_applied_or_displayed() {
        let applied = Settings {
            monitors: [("DP-1".to_owned(), choice("applied.png"))].into(),
            ..Settings::default()
        };
        let previous = vec![
            ("DP-1".to_owned(), "old.png".into()),
            ("DP-2".to_owned(), "before.png".into()),
        ];

        let requests = restore(
            Some(&applied),
            Some(&previous),
            &[Some("DP-1".to_owned()), Some("DP-2".to_owned())].into(),
            &monitors(&["DP-1", "DP-2", "DP-3"]),
        );

        assert_eq!(
            requests,
            Some(vec![
                Request::new(Some("DP-1"), &choice("applied.png")),
                Request::new(Some("DP-2"), &choice("before.png")),
            ])
        );
    }

    #[test]
    fn nothing_is_restored_without_knowing_what_was_displayed() {
        let requests = restore(None, None, &[None].into(), &monitors(&["DP-1"]));

        assert_eq!(requests, None);
    }
}
