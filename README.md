<p align="center">
  <img src="logo/cutlet-dark.png" alt="Gologah logo" width="128">
</p>

<h1 align="center">Cutlet</h1>

A simple offline video editor for Linux - Windows - MacOS. Cut out the part of a video you want, add a logo or text, and save it.

## Features

- Open a video by dropping it onto the window
- Preview with sound, and step through by 1 or 5 seconds
- Mark the start and end of a video
- Fast cut (no re-encoding, no quality loss) or exact cut (frame accurate, re-encodes)
- Logo or text watermark with position, size and opacity, optionally moving every few seconds
- Rotate by 90 or 180 degrees
- Show an intro image over the start of a clip
- English and Persian interface, dark and light appearance
- In-app updates

## Requirements

| System  | Supported |
|---------|-----------|
| Linux   | x86-64. The package is built on Ubuntu 22.04, so it needs that release or a system at least as new. |
| Windows | 64-bit Windows 10 or 11 |

### Keyboard shortcuts

| Key | Action |
|-----|--------|
| Space | Play or pause |
| I / O | Set the start / end |
| Left / Right | Move 5 seconds |
| Shift + Left / Right | Move 30 seconds |

## Settings

| Setting | Meaning |
|---------|---------|
| Videos folder | Videos in this folder are listed under the drop area |
| Created clips | Where clips are saved |
| Interface language | English or Persian |
| Cut type | Fast or exact |
| Appearance | Dark or light |

Settings are stored in `cutlet/settings.json` inside `$XDG_CONFIG_HOME` or `~/.config` (Linux), or `%APPDATA%` (Windows).

## Build from source

You need a recent stable [Rust](https://rustup.rs/) toolchain with 2024 edition support. On Ubuntu:

```sh
sudo apt install pkg-config libxkbcommon-dev ffmpeg
cargo run --release --locked
```

Checks run by CI:

```sh
cargo fmt --all -- --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --all-targets --locked
```

Some tests are skipped by default because they need FFmpeg with libx264: `cargo test -- --ignored`.

### Add a language

Copy `locales/en.json` to `locales/<tag>.json`, translate it (including `_name` and `_direction`), and add it to `CATALOGS` in `src/i18n.rs`. The tests report missing keys.

## Publish a release

Raise `version` in `Cargo.toml`, run `cargo update --workspace`, and push both files to `main`. The release workflow builds FFmpeg, the `.deb`, the Windows installer and the macOS `.dmg`, and attaches the FFmpeg source. Installed copies offer the update when the new version number is higher than theirs.

