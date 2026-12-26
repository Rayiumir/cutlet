# FFmpeg packages

The install buttons in **Settings** take the package for the running system from this folder:

| System | File |
|--------|------|
| Windows | `cutlet-ffmpeg-windows-x86_64.tar.gz` |
| Linux | `cutlet-ffmpeg-linux-x86_64.tar.gz` |
| macOS, Apple silicon | `cutlet-ffmpeg-macos-arm64.tar.gz` |
| macOS, Intel | `cutlet-ffmpeg-macos-x86_64.tar.gz` |

The release workflow builds them, puts them into the installers and attaches them to the release.
To get them without a release, run **Actions → FFmpeg packages → Run workflow** on GitHub,
download the artifacts and rename `ffmpeg-<system>.tar.gz` to the names above.
With `cargo run` (a debug build) this folder is used directly. Next to a portable program, make a
folder called `ffmpeg` and put the package in it.

To build the one for your own computer, from the project folder:

```sh
packaging/ffmpeg/build.sh packaging/ffmpeg/out
tar -czf ffmpeg/cutlet-ffmpeg-linux-x86_64.tar.gz -C packaging/ffmpeg/out .
```

The packages are not stored in git: they are large, and the programs in them are GPL, so they must
be distributed with their source (`cutlet-ffmpeg-source.tar.xz` on the releases page).
