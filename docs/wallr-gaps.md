# Missing wallr capabilities that limit wallr-ui

The goal is a wallr-ui that works with wallr as it is today. Each capability that wallr lacks is recorded here, with
its effect on the user and the workaround, so that it can be contributed to wallr later.

The entries come from reading
[one version of the wallr source](https://github.com/programmersd21/wallr/tree/8caf0e2132350c6ddeaa32739a59957ece954d32),
which all source links point to. They have not been tested against a running daemon, unless an entry says so.

## Expected behavior of Apply and Cancel

On a configuration screen, the user's edits are previewed on the monitors.

- Apply keeps what is previewed, and it becomes the starting point for the next edits.
- Cancel brings back what was displayed before those edits, for example the previous wallpaper.

## A preview is recorded like a permanent wallpaper change

- Effect on the user: every wallpaper they select in wallr-ui stays in the wallpaper history, and counts as their
  manual choice for the current workspace.
- Source: the
  [`preview` handler](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/lifecycle.rs#L541-L686).
- Workaround for Cancel: wallr-ui sends a `preview` of the applied or previous wallpaper. The tried wallpapers stay
  in the history.
- Workaround for Apply: wallr-ui sends the `preview` again, without `no_theme`, so that the theme is generated. Hooks
  and reload commands run a second time, and a video restarts.
- Capability to contribute: a temporary preview that records nothing, with commands to keep it or discard it.

## A preview runs the user's hooks and reload commands

- Effect on the user: their `hooks.before`, `hooks.after` and `reload` commands run for every wallpaper they try.
- Sources:
  - the [`preview` handler](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/lifecycle.rs#L581-L681),
  - the [configuration reference](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/docs/config-reference.md).
- Workaround: theme generation can be skipped with `no_theme`. No way to skip hooks or reload commands was found.
- Capability to contribute: a `preview` option that skips hooks and reload commands.

## No command returns the wallpaper each monitor displays

- Effect on the user: before their first Apply, Cancel depends on the wallpaper history. It is not available when
  `history.limit` is `0`. A monitor with no history entry keeps the previewed wallpaper.
- Sources:
  - the [list of commands](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-common/src/ipc.rs#L22),
  - the [history recording](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/history/mod.rs#L144-L171).
- Workaround: before the first preview, read entry `#1` of each monitor with `history_list`. `wallr history` returned
  one such entry per monitor on wallr 0.13.0. The monitor list in wallr-ui calls it the last recorded wallpaper.
- Not known: whether entry `#1` is still correct after a monitor has been blanked.
- Capability to contribute: a command that returns the wallpaper and its settings for each monitor.

## No command returns the scaling mode or frame rate in use

- Effect on the user: Cancel can bring back the previous wallpaper with a different scaling mode or video frame rate.
- Source: the [history entries](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/history/mod.rs#L144-L171)
  hold a path and a time only.
- Workaround: Cancel uses the settings of the last Apply. Before the first Apply, it sends Fill scaling and no frame
  rate. Reading the values is not implemented. The wallr source linked here writes both to
  [files in its cache directory](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/playback.rs#L1018-L1026),
  which are not part of the socket protocol.
- Capability to contribute: the same command as in the previous entry.

## Image effects cannot be previewed

- Effect on the user: they cannot try brightness, contrast, blur and the other image effects before saving them.
- Sources:
  - the [list of commands](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-common/src/ipc.rs#L22),
    where `preview` takes no image effects,
  - the [configuration reference](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/docs/config-reference.md),
    where image effects are read from the configuration file.
- Workaround: the user saves the effects, and wallr-ui then sends `reload` so that the monitors display them. The
  [`reload` handler](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/lifecycle.rs#L419) also runs the user's reload commands and
  applies the other changes made to the configuration file.
- Capability to contribute: image effects as a `preview` option.

## Image effects apply to every monitor

- Effect on the user: they cannot give one monitor its own brightness, blur or other image effect.
- Source: the [configuration reference](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/docs/config-reference.md), which has one `effects` section.
- Workaround: none. wallr-ui says that the effects apply to all monitors.
- Capability to contribute: not decided.

## A transition cannot be saved

- Effect on the user: the transition they choose lasts until they close wallr-ui, and wallr does not use it for its
  own wallpaper changes.
- Source: the [configuration reference](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/docs/config-reference.md), which has no transition setting.
- Workaround: none. wallr-ui says next to Save that the transition is not saved.
- Capability to contribute: a transition setting in the configuration file.

## No command lists the transitions or their settings

- Effect on the user: a transition added by a new wallr release does not show in wallr-ui until wallr-ui is updated.
- Sources:
  - the [list of commands](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-common/src/ipc.rs#L22),
  - the [transition definitions](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-common/src/effect.rs).
- Workaround: wallr-ui holds the list of built-in transitions and their settings. It reads the names of custom
  transitions from the [effects folder](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/docs/custom-effects.md).
- Capability to contribute: a command that returns the transitions, their settings and accepted values.

## A transition is played from the wallpaper already displayed

- Effect on the user: trying another transition on the same wallpaper shows little or nothing.
- Source: [`set_wallpaper`](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/playback.rs#L327-L351), which ignores an identical request
  and otherwise starts from what is displayed.
- Workaround: Play transition sends
  [`blank`](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/lifecycle.rs#L937), then the `preview`. The monitors turn black first. If
  wallr refuses the wallpaper, wallr-ui sends `restore`.
- Capability to contribute: a `preview` option that plays the transition from a given wallpaper.

## Responses are text written for people

- Effect on the user: a change in wallr's wording can stop wallr-ui from reading the history or the monitor list.
- Source: a [response](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-common/src/ipc.rs#L101)
  holds a success flag and a message only.
- Workaround: read the message text, and report a message that cannot be read.
- Capability to contribute: structured data in responses.

## A preview is rejected while playback is paused

- Effect on the user: they cannot try a wallpaper while video or GIF playback is paused.
- Source: the
  [`preview` handler](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/lifecycle.rs#L551-L556).
- Effect on Cancel: it is rejected too, until playback resumes.
- Workaround: show wallr's error message.
- Capability to contribute: not decided.

## The daemon does not announce changes

- Effect on the user: a stopped or restarted daemon, a new monitor or a new wallpaper shows in wallr-ui after up to
  a few seconds, not at once.
- Source: the [socket server](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/ipc/mod.rs) answers one request per connection, then closes it.
- Workaround: wallr-ui asks the daemon every three seconds.
- Capability to contribute: a command that keeps the connection open and sends events.

## No command lists what the daemon supports

- Effect on the user: the Settings view can be wrong about a daemon built from unreleased source, and shows Unknown
  when the version is unknown.
- Source: the [list of commands](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-common/src/ipc.rs#L22).
- Workaround: wallr-ui works out the supported features from the version.
- Capability to contribute: a command that returns the supported features.

## The version is unknown when no monitor is connected

- Effect on the user: with no monitor connected, wallr-ui cannot show the daemon version or refuse a version that is
  too old.
- Source: the [`info` handler](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/lifecycle.rs) returns an error when there is no
  output.
- Workaround: show the version as unknown.
- Capability to contribute: the version in the answer to `status`.

## Unknown `preview` options are ignored

- Effect on the user: a daemon older than the `preview` option that wallr-ui sends can apply the wallpaper without
  it, and report success.
- Source: the [command definition](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-common/src/ipc.rs#L22) does not reject unknown fields.
- Workaround: wallr-ui refuses daemons older than wallr 0.9.0.
- Capability to contribute: reject unknown fields, or report the supported options.

## No command lists the available wallpapers

- Effect on the user: they choose their wallpaper folders in wallr-ui, and their folders and favourites are known to
  wallr-ui only.
- Sources:
  - the [list of commands](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-common/src/ipc.rs#L22),
  - the [configuration reference](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/docs/config-reference.md),
    which has no wallpaper folder setting.
- Workaround: wallr-ui reads the folders itself and saves them with the favourites in `wallr-ui/library.json`.
- Capability to contribute: not decided.

## The frame rate limit cannot be saved for one wallpaper

- Effect on the user: the limit they save with one video applies to every video once wallr reloads its configuration.
  After a restart, a monitor keeps the limit that wallr recorded for it
  ([next entry](#the-recorded-wallpaper-takes-precedence-over-the-saved-one)).
- Source: the [configuration reference](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/docs/config-reference.md) has `daemon.max_fps` only.
- Workaround: wallr-ui saves the limit to `daemon.max_fps` when the wallpaper is a video and the limit is above 0.
- Capability to contribute: a frame rate limit for each wallpaper in the configuration file.

## The recorded wallpaper takes precedence over the saved one

- Effect on the user: if they save a choice without applying it, wallr can display another wallpaper after a restart,
  because it restores the last one it recorded, and a preview is recorded. The recorded scaling mode and frame rate
  also take precedence.
- Source: [`restore_cached_wallpaper`](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/playback.rs).
- Workaround: the user applies the choice as well as saving it.
- Capability to contribute: not decided.

## A monitor with its own file ignores the saved wallpaper

- Effect on the user: a monitor listed in `wallpaper.monitors` with a `file` keeps it instead of the wallpaper they
  saved for all monitors.
- Source: [`configured_wallpaper_path`](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/wayland.rs).
- Workaround: when the user saves a wallpaper for all monitors, wallr-ui removes the `file` of each connected monitor
  without its own choice. A monitor that is not connected keeps its `file`, as does every monitor when the daemon is
  not available.
- Capability to contribute: none. This is how wallr is configured.

## The scaling mode and frame rate limit cannot be saved for one monitor

- Effect on the user: they can preview and apply a scaling mode or frame rate limit for one monitor, but Save writes
  the values chosen for all monitors.
- Source: the [configuration reference](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/docs/config-reference.md),
  where an entry of `wallpaper.monitors` has a `name` and a `file` only.
- Workaround: wallr-ui says so next to Save.
- Capability to contribute: `mode` and `max_fps` in each entry of `wallpaper.monitors`.

## A monitor is identified by its connector only

- Effect on the user: a monitor moved to another connector is treated as another monitor, and does not get the
  wallpaper chosen or saved for it.
- Sources:
  - the [`monitor_list` handler](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/wallr-core/src/daemon/daemon/lifecycle.rs#L900-L918),
    which returns a name and a resolution,
  - the [configuration reference](https://github.com/programmersd21/wallr/blob/8caf0e2132350c6ddeaa32739a59957ece954d32/docs/config-reference.md),
    where `wallpaper.monitors` entries are matched by `name`.
- Workaround: none. wallr-ui shows the make and model that GTK reports for the same connector.
- Capability to contribute: the make, model and serial number in `monitor_list`, and matching on them.
