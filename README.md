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
an animated wallpaper engine for Wayland. It is in early development: you cannot
browse, preview or change wallpapers with it yet.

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

The window has three views: Library, Preview and Settings. If the wallr daemon is not
running, a banner offers to retry, and Settings shows what to do.

wallr-ui looks for the daemon at `$XDG_RUNTIME_DIR/wallr.sock`. A different
`daemon.socket` value in wallr's configuration is not read yet.

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md).

## License

MIT — see [LICENSE](LICENSE).
