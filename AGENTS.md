# AGENTS.md

Notes for anyone — human or otherwise — changing this repository.

## What this project is

A GTK4 and libadwaita user interface for wallr, a Wayland wallpaper engine.

wallr-ui drives a wallr daemon it does not own, and wallr's `preview` command is
not temporary: the daemon records it as the current wallpaper and adds it to the
history. wallr has no apply or cancel command, so wallr-ui keeps the last applied
settings and sends them again to undo a preview. wallr's configuration file is
`~/.config/wallr/config.yaml`, and only an explicit Save may write it.

wallr-ui first works with wallr as it is. When wallr lacks a capability, record it
in [docs/wallr-gaps.md](docs/wallr-gaps.md) with its effect on the user and the
workaround, so that it can be contributed to wallr later.

## Non-negotiable invariants

Each of these should be enforced by a hook or a test. An invariant nothing
checks is a comment, and it will be violated.

1. **`state/` uses no GTK, files or sockets** — enforced by `tests/architecture.rs`.
2. **Only `wallr/` opens the daemon socket, and it writes no files** — enforced by
   `tests/architecture.rs`.
3. **`config/`, `library/` and `preferences/` use no GTK or sockets** — enforced by `tests/architecture.rs`.
4. **Views do no file or socket access** — enforced by `tests/architecture.rs`.
5. **Applying never marks settings as saved, and saving never marks them as
   applied** — enforced by the tests in `src/state/workflow.rs`.
6. **Every text of the interface can be translated, and is translated in French** — enforced by
   `tests/translations.rs`. See [CONTRIBUTING.md](CONTRIBUTING.md#translations).

## Layout

```text
src/
├── main.rs           the wallr-ui binary
├── cli.rs            argument types only
├── error.rs          the binary's error type
├── files.rs          replaces a file in one step
├── i18n.rs           the texts in the language of the desktop
├── testing.rs        the display, home and daemon of the widget tests
├── state/            what the UI knows
│   ├── mod.rs        AppState: connection, daemon, monitors, workflow, preview
│   ├── daemon.rs     what the daemon reports
│   ├── effects.rs    image effects, saved and edited
│   ├── library.rs    wallpapers, filtering, favourites
│   ├── plan.rs       which requests preview, apply or cancel a choice
│   ├── preferences.rs wallr-ui's own preferences
│   ├── preview.rs    requests to the monitors, and what they replaced
│   ├── save.rs       where saving stands
│   ├── settings.rs   the choice for all monitors and for each one
│   ├── transition.rs wallr's transitions and their settings
│   └── workflow.rs   draft, applied and persisted settings
├── wallr/            the wallr daemon integration
│   ├── mod.rs        one poll of the daemon, one batch of previews
│   ├── client.rs     requests over the socket
│   ├── protocol.rs   commands and answer readers
│   └── socket.rs     where the socket is
├── config/           reads and saves wallr's configuration file, lists its shaders
├── preferences/      reads and saves wallr-ui/preferences.json
├── library/          the wallpaper files
│   ├── scan.rs       finds them in the folders
│   ├── thumbnail.rs  reduced copies of the images
│   └── settings.rs   the folders and favourites, in wallr-ui/library.json
└── ui/               the GTK4 and libadwaita interface
    ├── mod.rs        application activation
    ├── store.rs      holds AppState and notifies the views
    ├── connection.rs polls the daemon
    ├── previewer.rs  sends the draft to the monitors as it is edited
    ├── actions.rs    the Save, Apply and Cancel bar
    ├── window.rs     view switcher, banners and the saved message
    ├── monitors.rs   the monitors to choose for
    ├── preferences.rs loads and saves preferences, applies the color scheme
    ├── transition.rs, effects.rs        sections of the Preview view
    ├── scanner.rs    scans the library and saves its settings
    ├── thumbnails.rs loads thumbnails in the background
    └── library.rs, preview.rs, settings.rs    one per view
build.rs              compiles the translations into the binary
po/                   the list of messages and their translations
tests/
├── architecture.rs   the module boundaries
├── cli.rs            the binary without a display
└── translations.rs   the translations follow the source
```

There is no library crate: nothing here is a public API. Move logic into
modules of the binary, not into a `lib.rs`.

Views read `AppState` through `Store::subscribe` and change it through
`Store::update`. Blocking work runs on `gio::spawn_blocking`, and its result comes
back to the main loop before it touches the store.

## Tests

A change to a view comes with a widget test in the same file: see
[CONTRIBUTING.md](CONTRIBUTING.md#widget-tests).

## Style

**Every non-obvious line carries a comment saying why.** Not what — the code
says what. Ideally naming the failure it prevents. A comment that restates the
code is worse than none.

**Errors are typed and actionable.** `thiserror` for the error type, `miette` to render it at the
binary edge. A diagnostic must carry the two things the user does not
already know: what specifically failed, and what to do about it. Diagnostic
codes are `wallr_ui::<module>::<kind>`, and a code is a public identifier
users grep for — renaming one is a breaking change.

**Test names are sentences.** `an_unchanged_input_produces_no_output`, not
`test_run_2`. The name should say what would be broken if it failed.

## Commits

Conventional Commits, enforced by Commitizen with Emotional on `commit-msg`. The type becomes a
changelog heading, so choose it as if someone will read it in release notes —
because they will.

## Releases

Driven by gh-ship. Never bump a version or push a tag by hand: `cliff.toml`
derives the version from the commit history, `prepare-release` applies it, and
`.github/ship.yml` is the contract between them. See CONTRIBUTING.md.

## Before you push

Follow [CONTRIBUTING.md's validation guidance](CONTRIBUTING.md#before-you-push)
to choose checks relevant to the change and report any skipped checks in your
handoff or PR description.

## This repository is generated from a template

The toolchain, hooks, CI and release workflows come from
[rust.tpl](https://github.com/noirbizarre/rust.tpl) and are updated with
`git tpl update`. Files carrying template-owned content end with
project-specific section markers: add below them. Global mise tools instead go
between the begin/end project-specific tools markers inside `[tools]`.

Changing template-owned content here fixes it in one repository. Changing it in
the template fixes it in all of them — prefer that.
