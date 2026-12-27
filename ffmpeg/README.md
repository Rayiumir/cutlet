# FFmpeg packages

The install buttons in **Settings** take the package for the running system from this folder:

| System | File |
|--------|------|
| Windows | `cutlet-ffmpeg-windows-x86_64.tar.gz` |
| Linux | `cutlet-ffmpeg-linux-x86_64.tar.gz` |
| macOS, Apple silicon | `cutlet-ffmpeg-macos-arm64.tar.gz` |
| macOS, Intel | `cutlet-ffmpeg-macos-x86_64.tar.gz` |

These packages are built on your own computers and committed here; CI only puts them into the
installers. With `cargo run` (a debug build) this folder is used directly. Next to a portable
program, make a folder called `ffmpeg` and put the package in it.

To build the package for the system you are on, from the project folder:

```sh
packaging/ffmpeg/package.sh
```

| Run it on | Needs |
|-----------|-------|
| Linux | Docker (builds in Ubuntu 22.04, so the programs also run on older systems) |
| Windows | An MSYS2 MINGW64 shell with the tools listed in `packaging/ffmpeg/README.md` |
| macOS | `brew install nasm meson ninja cmake pkg-config`; each kind of Mac builds its own |

Build all four again whenever `packaging/ffmpeg/build.sh` changes. The programs are GPL: whoever
gets them must also be offered their source (`build.sh --source FILE`). The release workflow
attaches it to every release.
