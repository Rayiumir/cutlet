# Cutlet

Cutlet videos and lets you make offline clips from them, with an in-app player, trimming, and optional image or text watermarks.

## Features

- Preview a video, set start/end marks (I / O keys), and play the selection.
- Cut clips with or without re-encoding (fast copy, or exact re-encode).
- Add an image logo or text watermark, position and size it, and preview it on the video.
- Save clips to your clips folder and browse downloaded videos from the library.
- Drag and drop a video file onto the window to open it.


## Updates

On startup Cutlet checks GitHub for a new release. If one is available, a **"New Update"** pop-up appears with two options:

- **Update** — downloads the new binary, replaces the running executable, and relaunches the app.
- **Remind me later** — dismisses the notice for the current session.

## Settings

Proxy, download/clips folders, cut mode (fast vs exact), interface language (English / فارسی), and watermark defaults are stored in `<config>/cutlet/settings.json`.

## Building

```sh
cargo build --release
cargo test
```

FFmpeg and ffprobe are required at runtime for playback, frames, and clip export.

## License

MIT — see `LICENSE`. The bundled Vazirmatn font is under the SIL Open Font License (`assets/OFL.txt`).
