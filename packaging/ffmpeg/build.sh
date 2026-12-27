#!/usr/bin/env bash
# Builds the ffmpeg, ffprobe and ffplay that ship with Cutlet: only the parts the app uses,
# with every library linked in statically.
#
#   packaging/ffmpeg/build.sh OUTPUT_DIR            build the binaries for this machine
#   packaging/ffmpeg/build.sh --source FILE.tar.xz  pack the corresponding source (GPL)
#
# Needs: git, a C/C++ compiler, make, nasm, cmake, meson, ninja, pkg-config.
# Linux also needs the ALSA and PulseAudio headers for sound (libasound2-dev libpulse-dev).
# Windows: run inside an MSYS2 MINGW64 shell, or cross-compile from Linux with a MinGW
# toolchain on PATH:  CROSS=x86_64-w64-mingw32- packaging/ffmpeg/build.sh OUTPUT_DIR
#
# The result is GPL-2.0-or-later, because it includes x264. See README.md in this folder.
set -euo pipefail

# name | repository | commit | release
SOURCES="
zlib      https://github.com/madler/zlib.git         51b7f2abdade71cd9bb0e7a373ef2610ec6f9daf  v1.3.1
x264      https://github.com/mirror/x264.git         c24e06c2e184345ceb33eb20a15d1024d9fd3497  stable-2024-09
freetype  https://github.com/freetype/freetype.git   42608f77f20749dd6ddc9e0536788eaad70ea4b5  VER-2-13-3
fribidi   https://github.com/fribidi/fribidi.git     68162babff4f39c4e2dc164a5e825af93bda9983  v1.0.16
harfbuzz  https://github.com/harfbuzz/harfbuzz.git   3ef8709829a5884517ad91a97b32b9435b2f20d1  10.4.0
dav1d     https://github.com/videolan/dav1d.git      42b2b24fb8819f1ed3643aa9cf2a62f03868e3aa  1.5.1
sdl       https://github.com/libsdl-org/SDL.git      5d249570393f7a37e037abf22cd6012a4cc56a71  release-2.32.10
ffmpeg    https://github.com/FFmpeg/FFmpeg.git       db69d06eeeab4f46da15030a80d539efb4503ca8  n7.1.1
"

here="$(cd "$(dirname "$0")" && pwd)"
work="${FFMPEG_WORK:-$PWD/ffmpeg-build}"
# Use the short Windows path because configure splits compiler flags on spaces.
if [[ "$work" == *" "* ]] && command -v cygpath >/dev/null; then
  mkdir -p "$work"
  work="$(cygpath -u "$(cygpath -ams "$work")")"
  if [[ "$work" == *" "* ]]; then
    echo "Set FFMPEG_WORK to an absolute path without spaces." >&2
    exit 1
  fi
fi
src="$work/src"
deps="$work/deps"
jobs="${JOBS:-$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)}"
read -r -a meson <<<"${MESON:-meson}"

fetch() {
  mkdir -p "$src"
  while read -r name url commit _; do
    [ -n "$name" ] || continue
    if [ ! -d "$src/$name/.git" ]; then
      git init -q "$src/$name"
      git -C "$src/$name" config core.autocrlf false
      git -C "$src/$name" fetch -q --depth 1 "$url" "$commit"
      git -C "$src/$name" checkout -q FETCH_HEAD
    fi
    test "$(git -C "$src/$name" rev-parse HEAD)" = "$commit"
  done <<<"$SOURCES"
}

if [ "${1:-}" = "--source" ]; then
  out="${2:?usage: build.sh --source FILE.tar.xz}"
  fetch
  stage="$work/source/cutlet-ffmpeg-source"
  rm -rf "$work/source"
  mkdir -p "$stage" "$(dirname "$out")"
  while read -r name _; do
    [ -n "$name" ] || continue
    git -C "$src/$name" archive --prefix="$name/" HEAD | tar -x -C "$stage"
  done <<<"$SOURCES"
  cp "$here/build.sh" "$here/glibc-compat.c" "$here/README.md" "$stage/"
  tar -cJf "$out" -C "$work/source" cutlet-ffmpeg-source
  exit 0
fi

out="${1:?usage: build.sh OUTPUT_DIR}"
mkdir -p "$out" "$deps"
out="$(cd "$out" && pwd)"
fetch

# Only our own static libraries: nothing from the build machine may slip into the binaries.
export PKG_CONFIG_PATH="$deps/lib/pkgconfig"
export PKG_CONFIG_LIBDIR="$deps/lib/pkgconfig"

cross="${CROSS:-}"
system="$(uname -s)"
[ -z "$cross" ] || system=MINGW-cross
exe=""
threads="--enable-pthreads"
cxx_lib="-lstdc++"
ldflags="-L$deps/lib"
compat=""
case "$system" in
  Linux)
    # SDL needs the system's own pkg-config files to find the sound headers.
    # Built on a newer distribution, keep the programs able to run on older ones.
    glibc="$(getconf GNU_LIBC_VERSION | cut -d' ' -f2)"
    if [ "$(uname -m)" = x86_64 ] && [ "$(printf '2.38\n%s\n' "$glibc" | sort -V | head -n1)" = 2.38 ]; then
      mkdir -p "$work"
      compat="$work/glibc-compat.o"
      "${CC:-gcc}" -std=c11 -D_POSIX_C_SOURCE=200809L -O2 -fPIC -c "$here/glibc-compat.c" -o "$compat"
      ldflags="$ldflags -Wl,--wrap=fmod -Wl,--wrap=fmodf"
    fi
    ;;
  Darwin)
    cxx_lib="-lc++"
    export MACOSX_DEPLOYMENT_TARGET="${MACOSX_DEPLOYMENT_TARGET:-11.0}"
    ;;
  MINGW* | MSYS*)
    exe=".exe"
    threads="--enable-w32threads"
    ldflags="$ldflags -static"
    # LLVM toolchains bring libc++ instead of libstdc++.
    if "${cross}g++" --version | grep -q clang; then cxx_lib="-lc++"; fi
    ;;
  *)
    echo "unsupported system: $system" >&2
    exit 1
    ;;
esac

meson_cross=()
cmake_cross=()
x264_cross=()
ffmpeg_cross=()
if [ -n "$cross" ]; then
  mkdir -p "$work"
  cat >"$work/meson-cross.ini" <<CROSSFILE
[binaries]
c = '${cross}gcc'
cpp = '${cross}g++'
ar = '${cross}ar'
strip = '${cross}strip'
windres = '${cross}windres'
pkg-config = 'pkg-config'
[host_machine]
system = 'windows'
cpu_family = 'x86_64'
cpu = 'x86_64'
endian = 'little'
CROSSFILE
  meson_cross=(--cross-file "$work/meson-cross.ini")
  cmake_cross=(-DCMAKE_SYSTEM_NAME=Windows -DCMAKE_SYSTEM_PROCESSOR=x86_64
    "-DCMAKE_C_COMPILER=${cross}gcc" "-DCMAKE_CXX_COMPILER=${cross}g++"
    "-DCMAKE_RC_COMPILER=${cross}windres")
  x264_cross=(--host="${cross%-}" --cross-prefix="$cross")
  ffmpeg_cross=(--cross-prefix="$cross" --target-os=mingw32 --arch=x86_64 --pkg-config=pkg-config)
fi

meson_lib() {
  local name="$1"
  shift
  rm -rf "$work/build/$name"
  "${meson[@]}" setup "$work/build/$name" "$src/$name" --prefix="$deps" --libdir=lib \
    --buildtype=release --default-library=static --wrap-mode=nofallback \
    ${meson_cross[@]+"${meson_cross[@]}"} "$@"
  "${meson[@]}" install -C "$work/build/$name"
}

echo "== zlib"
rm -rf "$work/build/zlib" && mkdir -p "$work/build" && cp -r "$src/zlib" "$work/build/zlib"
if [ -n "$exe" ]; then
  make -C "$work/build/zlib" -f win32/Makefile.gcc PREFIX="$cross" -j"$jobs" libz.a
  make -C "$work/build/zlib" -f win32/Makefile.gcc PREFIX="$cross" install BINARY_PATH="$deps/bin" \
    INCLUDE_PATH="$deps/include" LIBRARY_PATH="$deps/lib" prefix="$deps"
else
  (cd "$work/build/zlib" && ./configure --static --prefix="$deps" && make -j"$jobs" install)
fi

echo "== x264"
rm -rf "$work/build/x264" && mkdir -p "$work/build/x264"
(cd "$work/build/x264" &&
  "$src/x264/configure" --prefix="$deps" --enable-static --enable-pic --disable-cli --disable-opencl \
    ${x264_cross[@]+"${x264_cross[@]}"} &&
  make -j"$jobs" install)

echo "== freetype"
# FreeType 2.13.3 probes bzip2 despite -Dbzip2=disabled. On MinGW, FFmpeg puts
# the resulting libbz2.dll.a before -lfreetype, leaving BZ2_* symbols unresolved.
sed "s/dependency('bzip2', required: false)/dependency('bzip2', required: get_option('bzip2'))/" \
  "$src/freetype/meson.build" >"$work/freetype-meson.build"
cp "$work/freetype-meson.build" "$src/freetype/meson.build"
grep -qF "dependency('bzip2', required: get_option('bzip2'))" "$src/freetype/meson.build"
meson_lib freetype -Dharfbuzz=disabled -Dbrotli=disabled -Dbzip2=disabled -Dpng=disabled \
  -Dzlib=system -Dtests=disabled

# Check FreeType before building HarfBuzz and SDL. pkg-config can succeed
# even when the link flags include an unwanted bzip2 import library.
if [ -n "$exe" ]; then
  ft_libs="$(pkg-config --static --print-errors --libs freetype2)"
  case "$ft_libs" in
    *-lbz2*|*libbz2.*)
      echo "FreeType unexpectedly links bzip2 despite -Dbzip2=disabled: $ft_libs" >&2
      exit 1
      ;;
  esac
fi

echo "== fribidi"
meson_lib fribidi -Ddocs=false -Dtests=false -Dbin=false

echo "== harfbuzz"
meson_lib harfbuzz -Dfreetype=enabled -Dglib=disabled -Dgobject=disabled -Dcairo=disabled \
  -Dicu=disabled -Dchafa=disabled -Dtests=disabled -Ddocs=disabled -Dutilities=disabled

echo "== dav1d"
meson_lib dav1d -Denable_tools=false -Denable_tests=false

echo "== SDL (for ffplay's sound)"
rm -rf "$work/build/sdl"
(
  # SDL looks for the system's sound libraries, which it loads at run time.
  unset PKG_CONFIG_LIBDIR
  cmake -S "$src/sdl" -B "$work/build/sdl" -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="$deps" -DCMAKE_INSTALL_LIBDIR=lib \
    -DSDL_SHARED=OFF -DSDL_STATIC=ON -DSDL_TEST=OFF ${cmake_cross[@]+"${cmake_cross[@]}"}
)
cmake --build "$work/build/sdl" --parallel "$jobs"
cmake --install "$work/build/sdl"
# Without these the preview would be silent, so don't let that slip into a release.
if [ "$system" = Linux ] && [ -z "${ALLOW_SILENT:-}" ]; then
  for driver in ALSA PULSEAUDIO; do
    grep -rqs "define SDL_AUDIO_DRIVER_$driver 1" "$deps/include/SDL2" || {
      echo "SDL was built without $driver: install libasound2-dev and libpulse-dev" >&2
      exit 1
    }
  done
fi

# What Cutlet asks of FFmpeg:
#   read   any video (all built-in decoders and demuxers, plus dav1d for AV1) and images
#   write  H.264 + AAC in MP4 (or copy the streams), raw frames and WAV for the preview
#   filter rotate, scale, pad, watermark and intro overlay, text (Persian needs HarfBuzz
#          and FriBidi)
encoders=libx264,aac,rawvideo,pcm_s16le,wrapped_avframe
muxers=mp4,mov,rawvideo,wav,null
filters=aformat,anull,aresample,atempo,atrim,color,colorchannelmixer,crop,drawtext,format,fps
filters=$filters,hflip,null,overlay,pad,rotate,scale,setpts,setsar,transpose,trim,vflip,vstack
protocols=file,pipe,tcp

configure=(
  --enable-gpl --enable-static --disable-shared --disable-autodetect --disable-doc --disable-debug --enable-small
  "$threads" --enable-network
  --enable-zlib --enable-libx264 --enable-libfreetype --enable-libharfbuzz --enable-libfribidi
  --enable-libdav1d --enable-sdl2
  --enable-ffmpeg --enable-ffprobe --enable-ffplay
  --disable-devices --disable-encoders --disable-muxers --disable-filters --disable-protocols
  --enable-encoder="$encoders" --enable-muxer="$muxers" --enable-filter="$filters"
  --enable-protocol="$protocols"
)

echo "== ffmpeg"
rm -rf "$work/build/ffmpeg" && mkdir -p "$work/build/ffmpeg"
(cd "$work/build/ffmpeg" &&
  "$src/ffmpeg/configure" --prefix="$work/install" "${configure[@]}" \
    ${ffmpeg_cross[@]+"${ffmpeg_cross[@]}"} \
    --pkg-config-flags=--static --extra-cflags="-I$deps/include" --extra-ldflags="$ldflags" \
    --extra-libs="${compat:+$compat -lm} $cxx_lib" || {
    # configure only says what failed; the reason is in its log, which CI would lose.
    tail -n 60 ffbuild/config.log >&2
    exit 1
  }
  make -j"$jobs")

for name in ffmpeg ffprobe ffplay; do
  cp "$work/build/ffmpeg/$name$exe" "$out/"
done

echo "== licences"
licences="$out/licenses"
rm -rf "$licences" && mkdir -p "$licences"
cp "$src/ffmpeg/COPYING.GPLv2" "$licences/GPL-2.0.txt"
cp "$src/ffmpeg/COPYING.LGPLv2.1" "$licences/LGPL-2.1.txt"
cp "$src/ffmpeg/LICENSE.md" "$licences/FFmpeg.md"
cp "$src/x264/COPYING" "$licences/x264.txt"
cp "$src/freetype/docs/FTL.TXT" "$licences/FreeType.txt"
cp "$src/fribidi/COPYING" "$licences/FriBidi.txt"
cp "$src/harfbuzz/COPYING" "$licences/HarfBuzz.txt"
cp "$src/dav1d/COPYING" "$licences/dav1d.txt"
cp "$src/sdl/LICENSE.txt" "$licences/SDL.txt"
cp "$src/zlib/LICENSE" "$licences/zlib.txt"

{
  echo "FFmpeg, FFprobe and FFplay as shipped with Cutlet"
  echo
  echo "These programs are free software under the GNU General Public License, version 2 or"
  echo "later (they include x264). Cutlet runs them as separate programs. The licence texts are"
  echo "in the licenses folder. The complete corresponding source, with the script that builds"
  echo "these binaries, is the file cutlet-ffmpeg-source.tar.xz attached to the same release:"
  echo "https://github.com/Rayiumir/cutlet/releases"
  echo
  echo "Portions of this software are copyright (c) The FreeType Project (https://freetype.org)."
  echo "All rights reserved."
  echo
  echo "Sources:"
  echo "$SOURCES"
  echo "FFmpeg configure options:"
  printf '  %s\n' "${configure[@]}"
} >"$out/NOTICE.txt"

# A cross-built program can't run here.
[ -n "$cross" ] || "$out/ffmpeg$exe" -hide_banner -version
