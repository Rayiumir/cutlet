# The FFmpeg that ships with Cutlet

`build.sh` builds `ffmpeg`, `ffprobe` and `ffplay` from pinned sources.

```sh
packaging/ffmpeg/build.sh packaging/ffmpeg/out
```

Tools needed: git, a C/C++ compiler, make, nasm, cmake, meson, ninja and pkg-config.
On Linux also `libasound2-dev` and `libpulse-dev` for sound. On Windows use an MSYS2 UCRT64 shell.
The macOS package workflow builds both architectures on Intel macOS; it cross-compiles Apple Silicon
with the Xcode SDK and checks that the resulting binaries contain the `arm64` architecture.
To do the same locally on macOS, set `FFMPEG_TARGET_ARCH=arm64` when invoking `build.sh`.

## What is in it

- All of FFmpeg's decoders, demuxers and parsers, plus dav1d for AV1, so any input video opens.
- Only the encoders (H.264, H.265, H.266, VP9, MPEG-4, AAC, Opus, Vorbis, MP3, raw), muxers
  (MP4, MOV, MKV, WebM, AVI, MP3, M4A, Ogg, Opus, WAV, raw), filters and protocols
  (`file`, `pipe`, `tcp`) that Cutlet uses.
- Nothing picked up from the build machine (`--disable-autodetect`).

If the app starts using a new filter, format or codec, add it to the lists in `build.sh`.

## Licences

| Part | Licence |
|------|---------|
| FFmpeg | LGPL-2.1-or-later; GPL-2.0-or-later when built with x264, as here |
| x264 | GPL-2.0-or-later |
| x265 | GPL-2.0-or-later |
| libvpx, Ogg, Vorbis, Opus | BSD-3-Clause |
| VVenC | BSD-3-Clause-Clear |
| LAME | LGPL-2.0-or-later |
| dav1d | BSD-2-Clause |
| FreeType | FreeType License (or GPL-2.0) |
| HarfBuzz | MIT |
| FriBidi | LGPL-2.1-or-later |
| SDL2, zlib | zlib |

So the three programs are GPL-2.0-or-later. Nothing non-free is enabled.

## When distributing

The release workflow does all of this for releases. The packages committed in `ffmpeg/` are also a
distribution, so publish the matching source when you push them to a public repository.

1. Ship `NOTICE.txt` and the `licenses` folder with the binaries.
2. Publish `cutlet-ffmpeg-source.tar.xz` (`build.sh --source FILE`) next to the binaries, in the
   same release. It must match them, so keep it for as long as the binaries are offered.

H.264 and AAC are also covered by patents in some countries. The licences above are about
copyright only; ask a lawyer if that matters for how you distribute Cutlet.

To update a library, change its commit and release name in `build.sh`.

## Windows verification

The build performs a static MinGW link against FreeType before building HarfBuzz.
Keep the dependency directory isolated. If the check fails, inspect
`ffmpeg-build/deps/lib/pkgconfig/freetype2.pc`. It should require zlib without bzip2.

The manual **FFmpeg packages** workflow extracts the Windows archive and runs all three
programs from Git Bash, including a one-frame drawtext, encode and decode test. To repeat
it on Windows from Git Bash with the binaries in `ffmpeg-out`:

```sh
bash packaging/ffmpeg/smoke.sh ffmpeg-out "$(cygpath -u "$WINDIR")/Fonts/arial.ttf"
```
