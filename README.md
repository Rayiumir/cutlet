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
- Logo or text watermark with position, size and opacity, optionally moving every few seconds
- Rotate by 90 or 180 degrees
- Show an intro image over the start of a clip
- English and Persian interface, dark and light appearance
- In-app updates

## Screenshots

<table class="table">
  <thead>
    <tr>
      <th scope="col" width="1000px">Add Video</th>
      <th scope="col" width="1000px">Edit & Video</th>
      <th scope="col" width="1000px">Watermark</th>
      <th scope="col" width="1000px">Settings</th>
    </tr>
  </thead>
  <tbody>
    <tr>
      <td>
        <img src="./screenshots/cutlet_1.png" width="100%" alt="Add Video">
      </td>
      </td>
      <td>
        <img src="./screenshots/Cutlet_2.png" width="100%" alt="Edit & Video">
      </td>
      <td>
        <img src="./screenshots/Cutlet_3.png" width="100%" alt="Watermark">
      </td>
      <td>
        <img src="./screenshots/Cutlet_4.png" width="100%" alt="Settings">
      </td>
    </tr>
  </tbody>
</table>

## Requirements

| System  | Supported |
|---------|-----------|
| Linux   | x86-64. The package is built on Ubuntu 22.04, so it needs that release or a system at least as new. |
| Windows | 64-bit Windows 10 or 11 |

Cutlet includes its own build of [FFmpeg](https://ffmpeg.org/), so you don't need to install it. The installers contain everything and work without an internet connection.

### Keyboard shortcuts

| Key | Action |
|-----|--------|
| Space | Play or pause |
| I / O | Set the start / end |
| Left / Right | Move 5 seconds |
| Shift + Left / Right | Move 30 seconds |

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

