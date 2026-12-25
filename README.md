<p align="center">
  <img src="logo/cutlet-dark.png" alt="Gologah logo" width="128">
</p>

<h1 align="center">Cutlet</h1>

A simple offline video editor for Linux and Windows. Cut out the part of a video you want, add a logo or text, and save it.

## Features

- Open a video by dropping it onto the window
- Preview with sound, and step through by 1 or 5 seconds
- Mark the start and end of a video
- Fast cut (no re-encoding, no quality loss) or exact cut (frame accurate, re-encodes)
- Logo or text watermark with position, size and opacity
- English and Persian interface, dark and light appearance
- In-app updates

## Requirements

| System  | Supported |
|---------|-----------|
| Linux   | x86-64. The package is built on Ubuntu 22.04, so it needs that release or a system at least as new. |
| Windows | 64-bit Windows 10 or 11 |

Cutlet uses [FFmpeg](https://ffmpeg.org/) (`ffmpeg`, `ffprobe` and, for sound, `ffplay`), which must be on your `PATH`.

## Install

Download the latest version from the [releases page](https://github.com/Rayiumir/cutlet/releases/latest).

### Linux

```sh
sudo apt install ./cutlet_*_amd64.deb
```

Cutlet then appears in the application menu under **Sound & Video** (**Multimedia** on some desktops).

### Windows

1. Install FFmpeg: `winget install Gyan.FFmpeg`
2. Run `cutlet-windows-x86_64.exe`. It is portable and needs no installer, so it has no Start menu entry or category.

Keep it in a folder you can write to, so that it can update itself.

## Using Cutlet

1. Drop a video onto the window.
2. Move to where the clip should begin and press **Start (I)**. Move to where it should end and press **End (O)**.
3. Optionally open **Watermark** and choose a logo image (PNG, JPG, WebP or BMP) or type some text. Drag it on the video to place it.
4. Press **Create clip**. A card shows the saved file, with buttons to play it or open its folder.

Supported video files: MP4, MKV, WebM, MOV, TS, M4V, FLV and AVI. Clips are saved as MP4. Existing files are never overwritten.

A watermark always re-encodes the video, even with fast cut selected. With a watermark and both times empty, the whole video is exported.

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

## Updates

At startup Cutlet asks GitHub whether a newer release exists. If so, you can choose **Update** or **Remind me later** (asks again after 24 hours).

**Update** downloads the release, checks its SHA-256 against the one GitHub publishes, installs it and restarts Cutlet.

- With the `.deb` package, your system asks for the administrator password (this needs `pkexec`).
- On Windows the program file is replaced in place.
- A copy built from source opens the releases page instead.

Cutlet connects to the internet only to check for and download updates. Your videos are never uploaded.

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

### Project layout

| Path | Contents |
|------|----------|
| `src/ui/` | Screens, menus and notifications |
| `src/jobs.rs`, `src/playback.rs` | Running FFmpeg |
| `src/watermark.rs` | Watermark rendering |
| `src/update.rs` | In-app updates |
| `locales/` | Interface texts |
| `packaging/` | Linux menu entry |

### Add a language

Copy `locales/en.json` to `locales/<tag>.json`, translate it (including `_name` and `_direction`), and add it to `CATALOGS` in `src/i18n.rs`. The tests report missing keys.

## Publish a release

Raise `version` in `Cargo.toml`, run `cargo update --workspace`, and push both files to `main`. The release workflow builds the `.deb` and `.exe`. Installed copies offer the update when the new version number is higher than theirs.

