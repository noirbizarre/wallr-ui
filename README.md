<h1 align="center">wallr-ui</h1>

<p align="center"><strong>GTK UI for wallr</strong></p>

<p align="center">
  <a href="https://github.com/noirbizarre/wallr-ui/actions/workflows/ci.yaml">
    <img src="https://github.com/noirbizarre/wallr-ui/actions/workflows/ci.yaml/badge.svg" alt="CI">
  </a>
  <a href="https://codecov.io/gh/noirbizarre/wallr-ui">
    <img src="https://codecov.io/gh/noirbizarre/wallr-ui/graph/badge.svg" alt="Codecov">
  </a>
  <img src="https://img.shields.io/github/v/release/noirbizarre/wallr-ui" alt="Release">
  <img src="https://img.shields.io/github/license/noirbizarre/wallr-ui" alt="License">
</p>

---

A GTK4 and libadwaita user interface for [wallr](https://github.com/programmersd21/wallr),
an animated wallpaper engine for Wayland. It is in early development: you can browse your wallpapers,
preview them on all or some of your monitors, choose the transition and image effects, apply or cancel the preview,
and save your choice to wallr's configuration.

## Installation

```bash
paru -S wallr-ui-bin  # or your AUR helper of choice
```

Or download the x86_64 Linux binary from the
[latest release](https://github.com/noirbizarre/wallr-ui/releases/latest).
It is built on Arch Linux and needs GTK4 and libadwaita installed.

## Usage

```bash
wallr-ui
```

The window has three views: Library, Preview and Settings. wallr-ui checks the wallr daemon every three seconds.
If the daemon is not running, or is older than wallr 0.9.0, a banner is shown and Settings explains what to do.
The [Settings view](#settings) shows more about the daemon.

wallr-ui looks for the daemon socket where wallr does: `WALLR_SOCKET`, then `daemon.socket` in wallr's
configuration file, then `$XDG_RUNTIME_DIR/wallr.sock`. If you start the daemon with `wallr -c <path>` and that
file sets another socket, set `WALLR_CONFIG` or `WALLR_SOCKET` for wallr-ui too.

## Language

wallr-ui is available in English and French. It follows the language of your desktop, which it reads from `LANGUAGE`,
`LC_ALL`, `LC_MESSAGES` and `LANG`. In any other language, it shows English. To start it once in another language:

```bash
LANGUAGE=en wallr-ui
```

The command line help, the messages that wallr reports and the details of a file that cannot be read stay in English.

To add or correct a translation, see [Translations](CONTRIBUTING.md#translations).

## Settings

The wallr daemon section shows:

- the connection status, with what to do when the daemon cannot be used, for example start it or install wallr,
- the socket that wallr-ui contacts,
- the daemon version, whether wallr-ui supports it, and whether it accepts custom transitions,
- the playback state and the last theme warning,
- the time and reason of the last connection problem, once the daemon is back.

Check again contacts the daemon at once. wallr has
[no command that lists what it supports](docs/wallr-gaps.md#no-command-lists-what-the-daemon-supports), so this is
worked out from its version.

The wallr-ui section holds preferences that do not change wallr's configuration:

- Color scheme: follow the system, light or dark.
- Preview wallpapers when selected: on by default. Turn it off so that your wallr hooks and reload commands do not run
  for every wallpaper you try. The monitors then change on Apply or Play transition only, including a monitor that you
  plug in again.

They are saved as soon as you change them, in `$XDG_CONFIG_HOME/wallr-ui/preferences.json`, or
`~/.config/wallr-ui/preferences.json`.

## Wallpaper library

The Library view shows the PNG, JPEG, WebP, GIF, MP4, WebM, MKV, MOV, AVI and M4V files in your folders and their
subfolders, which are the [formats wallr supports](https://github.com/programmersd21/wallr#supported-formats).
Hidden files and links to folders are skipped.

- Until you change the folders, the library shows `Wallpapers` in your Pictures folder, or the Pictures folder itself
  if there is no `Wallpapers`.
- Add or remove folders with the Folders button. Removing a folder keeps its files.
- Search by file or folder name, mark favourites with the star, and show only favourites.
- A click selects a wallpaper and previews it on your monitors. A double click or Enter also opens the Preview view.
- Use the Refresh button after adding or changing files.

Folders and favourites are saved in `$XDG_CONFIG_HOME/wallr-ui/library.json`, or `~/.config/wallr-ui/library.json`.
Folders and favourites do not change wallr's configuration file.

Videos show an icon instead of a thumbnail ([#15](https://github.com/noirbizarre/wallr-ui/issues/15)), and image
thumbnails are created again each time wallr-ui starts
([#14](https://github.com/noirbizarre/wallr-ui/issues/14)).

## Live preview

Selecting a wallpaper displays it on all your monitors, unless you turned this off in [Settings](#settings). In the
Preview view you can then change the scaling mode and, for a video, the frame rate limit, and the monitors follow. No
theme is generated for a preview.

## Monitors

The Preview view lists the connected monitors with their connector name, make and model, resolution, last recorded
wallpaper and chosen wallpaper. wallr does not report
[what a monitor displays](docs/wallr-gaps.md#no-command-returns-the-wallpaper-each-monitor-displays).

- Tick one or more monitors to choose a wallpaper, a scaling mode and a frame rate limit for them only. Ticking a
  monitor changes nothing on the monitors by itself.
- With All monitors ticked, what you change applies to every monitor. For example, changing the scaling mode keeps
  the different wallpapers of your monitors.
- A monitor that you unplug keeps its choice. If that choice changes while it is unplugged, the monitor receives it
  when you plug it in again.
- A monitor is known by its connector name, such as `DP-1`, so it counts as another monitor
  [on another connector](docs/wallr-gaps.md#a-monitor-is-identified-by-its-connector-only).

wallr records each preview like a permanent change
([details](docs/wallr-gaps.md#a-preview-is-recorded-like-a-permanent-wallpaper-change)):

- every wallpaper you try stays in the wallpaper history,
- your wallr hooks and reload commands run each time.

## Transitions

In the Transition section of the Preview view, you choose the transition that wallr plays when it changes a wallpaper,
its duration and the settings that this transition has, such as a direction or an intensity. With wallr 0.13 or newer,
the `.wgsl` files of your `wallr/effects` folder are listed too. A custom transition has a duration only.

- The transition applies to all monitors. Changing it sends nothing to the monitors by itself.
- Play transition turns the targeted monitors black, then displays their wallpaper with the transition. wallr runs
  your hooks and records the wallpaper, as for any preview. The button is disabled while wallr is paused.
- Apply keeps the transition for your next wallpapers, and Cancel brings back the last applied one.
- The transition [is not saved](docs/wallr-gaps.md#a-transition-cannot-be-saved), and wallr-ui does not keep it after
  you close it.

## Image effects

In the Image effects section of the Preview view, you set the brightness, contrast, saturation, gamma, blur, grayscale,
sepia and vignette of [all monitors](docs/wallr-gaps.md#image-effects-apply-to-every-monitor). The sliders start from
the values in wallr's configuration file.

You [cannot preview them](docs/wallr-gaps.md#image-effects-cannot-be-previewed): they are displayed after Save. Reset
sets the sliders to the values that change nothing, and Cancel brings back the saved values.

## Apply and Cancel

While your choice differs from what you last applied or saved, a bar at the bottom of every view offers Save, Apply
and Cancel.

- Apply keeps what you chose and generates its theme. wallr has no apply command, so wallr-ui sends the wallpaper
  again, which runs your hooks and reload commands a second time and restarts a video. wallr's configuration file is
  not changed.
  One theme is generated, from the wallpaper you chose last.
- Cancel brings back what you last applied to each monitor, and resets the controls to match.
- A monitor to which you have applied nothing since opening wallr-ui gets the wallpaper it had before your first
  preview. These wallpapers come back with Fill scaling and wallr's frame rate
  ([details](docs/wallr-gaps.md#no-command-returns-the-scaling-mode-or-frame-rate-in-use)). The Preview view lists
  them.
- Cancel is not available when wallr's history does not say what was displayed
  ([details](docs/wallr-gaps.md#no-command-returns-the-wallpaper-each-monitor-displays)).

If a preview, Apply or Cancel fails, a banner gives the reason and a Retry button, and your choices are kept. While the
wallr daemon is not available, you can keep editing, and the preview is sent when the daemon is back.

Closing wallr-ui leaves an unapplied preview on your monitors.

## Save

Save writes your choice to wallr's configuration file: `WALLR_CONFIG`, else `$XDG_CONFIG_HOME/wallr/config.yaml`,
else `~/.config/wallr/config.yaml`. Preview and Apply do not write it. Save works without the daemon and before Apply.

When you save image effects, wallr-ui then tells wallr to reload, which also runs your reload commands and applies the
other changes you made to the file. If wallr cannot reload, a banner says that the effects are saved but not displayed.
Saving only a wallpaper does not reload wallr.

| Your choice | Setting |
|---|---|
| Wallpaper for all monitors | `wallpaper.default` |
| Wallpaper of one monitor | the `file` of its entry in `wallpaper.monitors` |
| Scaling mode for all monitors | `wallpaper.mode` |
| Frame rate limit for all monitors, for a video and above 0 | `daemon.max_fps` |
| Image effects you changed | the `effects` section |

When you save a wallpaper for all monitors, the `file` of each connected monitor without its own choice is removed,
so that the monitor displays `wallpaper.default`. The entries of unplugged monitors are kept. The scaling mode and
frame rate limit of one monitor
[cannot be saved](docs/wallr-gaps.md#the-scaling-mode-and-frame-rate-limit-cannot-be-saved-for-one-monitor).

Other settings and comments are kept. A "Saved" message appears once the file is written. If saving fails, a banner
gives the reason and a Retry button, and the file is left as it was. Save refuses a wallpaper path containing `$NAME`
or `${`, because wallr expands these as variables.

A saved setting may not be what wallr displays
([frame rate](docs/wallr-gaps.md#the-frame-rate-limit-cannot-be-saved-for-one-wallpaper),
[startup](docs/wallr-gaps.md#the-recorded-wallpaper-takes-precedence-over-the-saved-one),
[per monitor](docs/wallr-gaps.md#a-monitor-with-its-own-file-ignores-the-saved-wallpaper)).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT — see [LICENSE](LICENSE).
