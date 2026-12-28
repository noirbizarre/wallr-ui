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
preview them on your monitors, apply or cancel the preview, and save your choice to wallr's configuration.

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
When the daemon is reachable, Settings shows its version, playback state and last theme warning.

wallr-ui looks for the daemon socket where wallr does: `WALLR_SOCKET`, then `daemon.socket` in wallr's
configuration file, then `$XDG_RUNTIME_DIR/wallr.sock`. If you start the daemon with `wallr -c <path>` and that
file sets another socket, set `WALLR_CONFIG` or `WALLR_SOCKET` for wallr-ui too.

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

Selecting a wallpaper displays it on all your monitors. In the Preview view you can then change the scaling mode and,
for a video, the frame rate limit, and the monitors follow. No theme is generated for a preview.

wallr records each preview like a permanent change
([details](docs/wallr-gaps.md#a-preview-is-recorded-like-a-permanent-wallpaper-change)):

- every wallpaper you try stays in the wallpaper history,
- your wallr hooks and reload commands run each time.

## Apply and Cancel

While your choice differs from what you last applied or saved, a bar at the bottom of every view offers Save, Apply
and Cancel.

- Apply keeps what you chose and generates its theme. wallr has no apply command, so wallr-ui sends the wallpaper
  again, which runs your hooks and reload commands a second time and restarts a video. wallr's configuration file is
  not changed.
- Cancel brings back what you last applied, and resets the controls to match.
- If you have not applied anything since opening wallr-ui, Cancel gives each monitor the wallpaper it had before your
  first preview, and leaves no wallpaper selected. These wallpapers come back with Fill scaling and wallr's frame rate
  ([details](docs/wallr-gaps.md#no-command-returns-the-scaling-mode-or-frame-rate-in-use)). The Preview view lists
  them.
- Cancel is not available when wallr's history does not say what was displayed
  ([details](docs/wallr-gaps.md#no-command-returns-the-wallpaper-each-monitor-displays)).

If a preview, Apply or Cancel fails, a banner gives the reason and a Retry button, and your choices are kept. While the
wallr daemon is not available, you can keep editing, and the preview is sent when the daemon is back.

Closing wallr-ui leaves an unapplied preview on your monitors.

## Save

Save writes your choice to wallr's configuration file: `WALLR_CONFIG`, else `$XDG_CONFIG_HOME/wallr/config.yaml`,
else `~/.config/wallr/config.yaml`. Preview and Apply do not write it. Save works without the daemon and before Apply,
and it does not reload wallr.

| Your choice | Setting |
|---|---|
| Wallpaper | `wallpaper.default` |
| Scaling mode | `wallpaper.mode` |
| Frame rate limit, for a video and above 0 | `daemon.max_fps` |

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
