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
an animated wallpaper engine for Wayland. It is in early development: you can browse your wallpapers
and preview them on your monitors, but you cannot undo a preview or save it to wallr's configuration yet.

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
wallr's configuration file is not changed.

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

You cannot undo a preview from wallr-ui yet ([#7](https://github.com/noirbizarre/wallr-ui/issues/7)). The Preview view
lists the wallpaper each monitor had before your first preview, so that you can select it again.

If a preview fails, a banner gives the reason and a Retry button, and your choices are kept. While the wallr daemon is
not available, you can keep editing, and the preview is sent when the daemon is back.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT — see [LICENSE](LICENSE).
