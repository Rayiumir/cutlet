#!/usr/bin/env bash
# Builds the ffmpeg, ffprobe and ffplay that ship with Cutlet: only the parts the app uses,
# with every library linked in statically.
#
#   packaging/ffmpeg/build.sh OUTPUT_DIR            build the binaries for this machine
#   packaging/ffmpeg/build.sh --source FILE.tar.xz  pack the corresponding source (GPL)
#
# On macOS, set FFMPEG_TARGET_ARCH=arm64 to cross-compile Apple Silicon binaries.
# Needs: git, a C/C++ compiler, make, nasm, cmake, meson, ninja, pkg-config.
# Linux also needs the ALSA and PulseAudio headers for sound (libasound2-dev libpulse-dev).
# Windows: run inside an MSYS2 UCRT64 shell, or cross-compile from Linux with a MinGW
# toolchain on PATH:  CROSS=x86_64-w64-mingw32- packaging/ffmpeg/build.sh OUTPUT_DIR
#
# The result is GPL-2.0-or-later, because it includes x264. See README.md in this folder.
set -euo pipefail

# name | repository | commit | release
SOURCES="

# LAME (MP3) has no official git repository: it comes from its release archive.
LAME_URL="https://downloads.sourceforge.net/project/lame/lame/3.100/lame-3.100.tar.gz"
LAME_SHA256="ddfe36cab873794038ae2c1210557ad34857a4b6bdc515785d1da9e175b1da1e"
zlib      https://github.com/madler/zlib.git         51b7f2abdade71cd9bb0e7a373ef2610ec6f9daf  v1.3.1
x264      https://github.com/mirror/x264.git         c24e06c2e184345ceb33eb20a15d1024d9fd3497  stable-2024-09
freetype  https://github.com/freetype/freetype.git   42608f77f20749dd6ddc9e0536788eaad70ea4b5  VER-2-13-3
fribidi   https://github.com/fribidi/fribidi.git     68162babff4f39c4e2dc164a5e825af93bda9983  v1.0.16
harfbuzz  https://github.com/harfbuzz/harfbuzz.git   3ef8709829a5884517ad91a97b32b9435b2f20d1  10.4.0
dav1d     https://github.com/videolan/dav1d.git      42b2b24fb8819f1ed3643aa9cf2a62f03868e3aa  1.5.1
sdl       https://github.com/libsdl-org/SDL.git      5d249570393f7a37e037abf22cd6012a4cc56a71  release-2.32.10
x265      https://github.com/videolan/x265.git       419182243fb2e2dfbe91dfc45a51778cf704f849  3.4
libvpx    https://github.com/webmproject/libvpx.git   d168454ecd099805c675d4a98c66f4891373302a  v1.15.2
ogg       https://github.com/xiph/ogg.git             be05b13e98b048f0b5a0f5fa8ce514d56db5f822  v1.3.6
vorbis    https://github.com/xiph/vorbis.git          0657aee69dec8508a0011f47f3b69d7538e9d262  v1.3.7
opus      https://github.com/xiph/opus.git            ddbe48383984d56acd9e1ab6a090c54ca6b735a6  v1.5.2
vvenc     https://github.com/fraunhoferhhi/vvenc.git  ca1af4a2bcfcf9cd9fea1bacb1f73037af253bda  v1.13.1
ffmpeg    https://github.com/FFmpeg/FFmpeg.git       db69d06eeeab4f46da15030a80d539efb4503ca8  n7.1.1
"

here="$(cd "$(dirname "$0")" && pwd)"
work="${FFMPEG_WORK:-$PWD/ffmpeg-build}"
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
  if [ ! -f "$src/lame.tar.gz" ]; then
    curl -fsSL --retry 3 -o "$src/lame.tar.gz.part" "$LAME_URL"
    mv "$src/lame.tar.gz.part" "$src/lame.tar.gz"
  fi
  local sum
  if command -v sha256sum >/dev/null; then sum="$(sha256sum "$src/lame.tar.gz")"
  else sum="$(shasum -a 256 "$src/lame.tar.gz")"; fi
  test "${sum%% *}" = "$LAME_SHA256" || { echo "lame.tar.gz: checksum mismatch" >&2; exit 1; }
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
  cp "$src/lame.tar.gz" "$stage/"
  cp "$here/build.sh" "$here/smoke.sh" "$here/glibc-compat.c" "$here/README.md" "$stage/"
  tar -cJf "$out" -C "$work/source" cutlet-ffmpeg-source
  exit 0
fi

out="${1:?usage: build.sh OUTPUT_DIR}"
mkdir -p "$out" "$work"
out="$(cd "$out" && pwd)"
work="$(cd "$work" && pwd)"
# FFmpeg configure and pkg-config split compiler flags on spaces.
if [[ "$work" == *" "* ]] && command -v cygpath >/dev/null; then
  work="$(cygpath -u "$(cygpath -ams "$work")")"
fi
if [[ "$work" == *" "* ]]; then
  echo "FFMPEG_WORK must not contain spaces: $work" >&2
  echo "Set FFMPEG_WORK to a path without spaces." >&2
  exit 1
fi
src="$work/src"
deps="$work/deps"
mkdir -p "$deps"
fetch

cross="${CROSS:-}"
target_arch="${FFMPEG_TARGET_ARCH:-native}"
system="$(uname -s)"
[ -z "$cross" ] || system=MINGW-cross
exe=""
threads="--enable-pthreads"
cxx_lib="-lstdc++"
ldflags="-L$deps/lib"
compat=""
cross_darwin=false
case "$system" in
  Linux)
    if [ "$target_arch" != native ]; then
      echo "FFMPEG_TARGET_ARCH is only supported on macOS." >&2
      exit 1
    fi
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
    case "$target_arch" in
      native) ;;
      arm64)
        if [ "$(uname -m)" != arm64 ]; then
          sdk="$(xcrun --sdk macosx --show-sdk-path)"
          clang="$(xcrun --sdk macosx --find clang)"
          clangxx="$(xcrun --sdk macosx --find clang++)"
          target_flags="-arch arm64 -isysroot $sdk -mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET"
          export CC="$clang" CXX="$clangxx"
          export AR="$(xcrun --sdk macosx --find ar)"
          export RANLIB="$(xcrun --sdk macosx --find ranlib)"
          export CFLAGS="${CFLAGS:-} $target_flags"
          export CXXFLAGS="${CXXFLAGS:-} $target_flags"
          export LDFLAGS="${LDFLAGS:-} $target_flags"
          cross_darwin=true
        fi
        ;;
      *)
        echo "unsupported macOS target architecture: $target_arch" >&2
        exit 1
        ;;
    esac
    ;;
  MINGW* | MSYS*)
    if [ "$target_arch" != native ]; then
      echo "FFMPEG_TARGET_ARCH is only supported on macOS." >&2
      exit 1
    fi
    exe=".exe"
    threads="--enable-w32threads"
    ldflags="$ldflags -static"
    # LLVM toolchains bring libc++ instead of libstdc++.
    case "$("${cross}g++" --version)" in *clang*) cxx_lib="-lc++" ;; esac
    ;;
  *)
    echo "unsupported system: $system" >&2
    exit 1
    ;;
esac

# Only our own static libraries: nothing from the build machine may slip into the binaries.
pkgconfig_dir="$deps/lib/pkgconfig"
case "$system" in
  MINGW* | MSYS*) pkgconfig_dir="$(cygpath -u "$pkgconfig_dir")" ;;
esac
export PKG_CONFIG_PATH="$pkgconfig_dir"
export PKG_CONFIG_LIBDIR="$pkgconfig_dir"

meson_cross=()
cmake_cross=()
x264_cross=()
ffmpeg_cross=()
ffmpeg_extra_cflags="-I$deps/include"
ffmpeg_extra_ldflags="$ldflags"
if [ "$cross_darwin" = true ]; then
  cat >"$work/meson-cross.ini" <<CROSSFILE
[binaries]
c = ['xcrun', '--sdk', 'macosx', 'clang']
cpp = ['xcrun', '--sdk', 'macosx', 'clang++']
ar = 'ar'
strip = 'strip'
pkg-config = 'pkg-config'

[host_machine]
system = 'darwin'
cpu_family = 'aarch64'
cpu = 'aarch64'
endian = 'little'

[properties]
needs_exe_wrapper = true

[built-in options]
c_args = ['-arch', 'arm64', '-isysroot', '$sdk', '-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET']
cpp_args = ['-arch', 'arm64', '-isysroot', '$sdk', '-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET']
c_link_args = ['-arch', 'arm64', '-isysroot', '$sdk', '-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET']
cpp_link_args = ['-arch', 'arm64', '-isysroot', '$sdk', '-mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET']
CROSSFILE
  meson_cross=(--cross-file "$work/meson-cross.ini")
  cmake_cross=("-DCMAKE_OSX_ARCHITECTURES=arm64" "-DCMAKE_OSX_SYSROOT=$sdk"
    "-DCMAKE_OSX_DEPLOYMENT_TARGET=$MACOSX_DEPLOYMENT_TARGET")
  x264_cross=(--host=aarch64-apple-darwin)
  ffmpeg_cross=(--enable-cross-compile --target-os=darwin --arch=aarch64 --sysroot="$sdk" --cc="$CC")
  ffmpeg_extra_cflags="-arch arm64 -isysroot $sdk -mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET $ffmpeg_extra_cflags"
  ffmpeg_extra_ldflags="-arch arm64 -isysroot $sdk -mmacosx-version-min=$MACOSX_DEPLOYMENT_TARGET $ffmpeg_extra_ldflags"
elif [ -n "$cross" ]; then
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
  local name="$1" source_dir="$src/$1"
  if [ "$name" = freetype ]; then source_dir="$work/build/freetype-src"; fi
  shift
  rm -rf "$work/build/$name"
  "${meson[@]}" setup "$work/build/$name" "$source_dir" --prefix="$deps" --libdir=lib \
    --buildtype=release --default-library=static --wrap-mode=nofallback \
    ${meson_cross[@]+"${meson_cross[@]}"} "$@"
  "${meson[@]}" install -C "$work/build/$name"
}

echo "== zlib"
rm -rf "$work/build/zlib" && mkdir -p "$work/build" && cp -r "$src/zlib" "$work/build/zlib"
if [ -n "$exe" ]; then
  make -C "$work/build/zlib" -f win32/Makefile.gcc PREFIX="$cross" SHARED_MODE=0 -j"$jobs" libz.a
  make -C "$work/build/zlib" -f win32/Makefile.gcc PREFIX="$cross" SHARED_MODE=0 install BINARY_PATH="$deps/bin" \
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
# FreeType searches for bzip2 even when told not to, and would then list it in freetype2.pc,
# where FFmpeg can't resolve it. Make that search obey -Dbzip2=disabled.
# Patch a fresh copy so repeated builds never dirty the pinned checkout.
ft_src="$work/build/freetype-src"
rm -rf "$ft_src"
mkdir -p "$ft_src"
git -C "$src/freetype" archive HEAD | tar -x -C "$ft_src"
sed "s/dependency('bzip2', required: false)/dependency('bzip2', required: get_option('bzip2'))/" \
  "$ft_src/meson.build" >"$ft_src/meson.build.new"
mv "$ft_src/meson.build.new" "$ft_src/meson.build"
grep -qF "dependency('bzip2', required: get_option('bzip2'))" "$ft_src/meson.build"
meson_lib freetype -Dharfbuzz=disabled -Dbrotli=disabled -Dbzip2=disabled -Dpng=disabled \
  -Dzlib=system -Dtests=disabled

if [ -n "$exe" ]; then
  # A successful Meson lookup doesn't prove FFmpeg can link the static archive.
  # Run the same header/symbol test before building the rest of the dependencies.
  echo "== checking static FreeType for Windows"
  pkg-config --print-errors --exists freetype2
  ft_flags="$(pkg-config --static --cflags --libs freetype2 | tr -d '\r')"
  dump_ft_pc() {
    for pc in "$deps/lib/pkgconfig/freetype2.pc" "$deps/lib/pkgconfig/zlib.pc"; do
      [ -f "$pc" ] || continue
      echo "--- $pc" >&2
      cat "$pc" >&2
    done
  }
  case "$ft_flags" in
    *-lbz2*|*-lbzip2*|*libbz2.*|*.dll.a*)
      echo "FreeType unexpectedly links bzip2 or a DLL import library: $ft_flags" >&2
      dump_ft_pc
      exit 1 ;;
  esac
  cat >"$work/build/check-ft.c" <<'C'
#include <ft2build.h>
#include FT_FREETYPE_H
int main(void) {
    FT_Library lib;
    if (FT_Init_FreeType(&lib)) return 1;
    return FT_Done_FreeType(lib);
}
C
  # pkg-config emits a list of compiler arguments, as used by configure.
  read -r -a ft_args <<<"$ft_flags"
  if ! "${cross}gcc" -static "$work/build/check-ft.c" -o "$work/build/check-ft.exe" "${ft_args[@]}"; then
    echo "Static FreeType link test failed with flags: $ft_flags" >&2
    dump_ft_pc
    exit 1
  fi
  if [ -z "$cross" ]; then "$work/build/check-ft.exe"; fi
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

cmake_lib() {
  local name="$1" source_dir="$2"
  shift 2
  rm -rf "$work/build/$name"
  cmake -S "$source_dir" -B "$work/build/$name" -G Ninja -DCMAKE_BUILD_TYPE=Release \
    -DCMAKE_INSTALL_PREFIX="$deps" -DCMAKE_INSTALL_LIBDIR=lib -DCMAKE_PREFIX_PATH="$deps" \
    -DCMAKE_POLICY_VERSION_MINIMUM=3.5 -DBUILD_SHARED_LIBS=OFF \
    ${cmake_cross[@]+"${cmake_cross[@]}"} "$@"
  cmake --build "$work/build/$name" --parallel "$jobs"
}

echo "== ogg, vorbis, opus"
cmake_lib ogg "$src/ogg" -DBUILD_TESTING=OFF -DINSTALL_DOCS=OFF
cmake --install "$work/build/ogg"
# CMake cross-compiles only look in the dependency folder when told where Ogg is.
cmake_lib vorbis "$src/vorbis" -DOGG_INCLUDE_DIR="$deps/include" -DOGG_LIBRARY="$deps/lib/libogg.a"
cmake --install "$work/build/vorbis"
cmake_lib opus "$src/opus" -DOPUS_BUILD_PROGRAMS=OFF -DOPUS_BUILD_TESTING=OFF
cmake --install "$work/build/opus"

echo "== lame"
rm -rf "$work/build/lame" && mkdir -p "$work/build/lame"
tar -xzf "$src/lame.tar.gz" -C "$work/build/lame" --strip-components=1
lame_host=()
[ -z "$cross" ] || lame_host=(--host="${cross%-}")
[ "$cross_darwin" != true ] || lame_host=(--host=arm-apple-darwin)
(cd "$work/build/lame" &&
  ./configure --prefix="$deps" --disable-shared --enable-static --disable-frontend \
    --disable-gtktest ${lame_host[@]+"${lame_host[@]}"} &&
  make -j"$jobs" install)

echo "== libvpx (VP9)"
vpx_target=()
vpx_cross=""
if [ -n "$exe" ]; then
  vpx_target=(--target=x86_64-win64-gcc)
  vpx_cross="$cross"
elif [ "$cross_darwin" = true ]; then
  vpx_target=(--target=arm64-darwin20-gcc)
fi
rm -rf "$work/build/libvpx" && mkdir -p "$work/build/libvpx"
(cd "$work/build/libvpx" &&
  CROSS="$vpx_cross" "$src/libvpx/configure" --prefix="$deps" --enable-static --disable-shared \
    --enable-pic --enable-vp9-highbitdepth --disable-examples --disable-tools --disable-docs \
    --disable-unit-tests ${vpx_target[@]+"${vpx_target[@]}"} &&
  make -j"$jobs" install)

echo "== x265"
# Built from an export without .git, so that the version is read from x265Version.txt.
x265_src="$work/build/x265-src"
rm -rf "$x265_src" && mkdir -p "$x265_src"
git -C "$src/x265" archive HEAD | tar -x -C "$x265_src"
# Current CMake no longer accepts these old policy settings.
sed -E '/cmake_policy\(SET CMP00(25|54) OLD\)/d' "$x265_src/source/CMakeLists.txt" \
  >"$x265_src/source/CMakeLists.new"
mv "$x265_src/source/CMakeLists.new" "$x265_src/source/CMakeLists.txt"
x265_opts=(-DENABLE_SHARED=OFF -DENABLE_CLI=OFF)
if [ "$cross_darwin" = true ]; then
  x265_opts+=(-DCMAKE_SYSTEM_NAME=Darwin -DCMAKE_SYSTEM_PROCESSOR=arm64 -DENABLE_ASSEMBLY=OFF)
elif [ "$system" = Darwin ] && [ "$(uname -m)" = arm64 ]; then
  x265_opts+=(-DENABLE_ASSEMBLY=OFF)
fi
# A 10-bit library linked into the 8-bit one, for the High10 and High422 profiles.
cmake_lib x265-10 "$x265_src/source" "${x265_opts[@]}" -DHIGH_BIT_DEPTH=ON -DEXPORT_C_API=OFF
cp "$work/build/x265-10/libx265.a" "$deps/lib/libx265_main10.a"
cmake_lib x265 "$x265_src/source" "${x265_opts[@]}" -DEXTRA_LIB="$deps/lib/libx265_main10.a" \
  -DEXTRA_LINK_FLAGS="-L$deps/lib" -DLINKED_10BIT=ON
cmake --install "$work/build/x265"
if [ "$system" = Darwin ]; then
  libtool -static -o "$deps/lib/libx265.a" "$work/build/x265/libx265.a" "$deps/lib/libx265_main10.a"
else
  printf 'create %s\naddlib %s\naddlib %s\nsave\nend\n' "$deps/lib/libx265.a" \
    "$work/build/x265/libx265.a" "$deps/lib/libx265_main10.a" | "${cross}ar" -M
fi

echo "== vvenc (H.266)"
cmake_lib vvenc "$src/vvenc" -DVVENC_LIBRARY_ONLY=ON -DVVENC_ENABLE_LINK_TIME_OPT=OFF \
  -DVVENC_ENABLE_WERROR=OFF
cmake --install "$work/build/vvenc"

# What Cutlet asks of FFmpeg:
#   read   any video (all built-in decoders and demuxers, plus dav1d for AV1) and images
#   write  H.264, H.265, H.266, VP9 and MPEG-4 video, AAC, Opus, Vorbis and MP3 sound, in the
#          containers Cutlet offers (or copy the streams); raw frames and WAV for the preview
#   filter rotate, scale, pad, join, mix, watermark and intro overlay, text (Persian needs HarfBuzz
#          and FriBidi)
encoders=libx264,libx265,libvpx_vp9,libvvenc,mpeg4,aac,libopus,libvorbis,libmp3lame
encoders=$encoders,rawvideo,pcm_s16le,wrapped_avframe
muxers=mp4,mov,matroska,webm,avi,mp3,ipod,ogg,opus,rawvideo,wav,null
filters=aformat,anull,aresample,atempo,atrim,color,colorchannelmixer,crop,drawtext,format,fps
filters=$filters,hflip,null,overlay,pad,rotate,scale,setpts,setsar,transpose,trim,vflip,vstack
filters=$filters,amix,anullsink,anullsrc,apad,asetpts,concat,setdar,volume
protocols=file,pipe,tcp

configure=(
  --enable-gpl --enable-static --disable-shared --disable-autodetect --disable-doc --disable-debug --enable-small
  "$threads" --enable-network
  --enable-zlib --enable-libx264 --enable-libx265 --enable-libvpx --enable-libvvenc
  --enable-libopus --enable-libvorbis --enable-libmp3lame --enable-libfreetype --enable-libharfbuzz --enable-libfribidi
  --enable-libdav1d --enable-sdl2
  --enable-ffmpeg --enable-ffprobe --enable-ffplay
  --disable-devices --disable-encoders --disable-muxers --disable-filters --disable-protocols
  --enable-encoder="$encoders" --enable-muxer="$muxers" --enable-filter="$filters"
  --enable-protocol="$protocols"
)

echo "== ffmpeg"
if ! pkg-config --static --exists freetype2; then
  echo "pkg-config cannot find the FreeType library built by this script." >&2
  pkg-config --debug --static --modversion freetype2 >&2 || true
  find "$deps/lib/pkgconfig" -maxdepth 1 -type f -print >&2
  exit 1
fi
rm -rf "$work/build/ffmpeg" && mkdir -p "$work/build/ffmpeg"
(
  cd "$work/build/ffmpeg" || exit 1
  "$src/ffmpeg/configure" --prefix="$work/install" "${configure[@]}" \
    ${ffmpeg_cross[@]+"${ffmpeg_cross[@]}"} \
    --pkg-config-flags=--static --extra-cflags="$ffmpeg_extra_cflags" --extra-ldflags="$ffmpeg_extra_ldflags" \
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
cp "$src/x265/COPYING" "$licences/x265.txt"
cp "$src/libvpx/LICENSE" "$licences/libvpx.txt"
cp "$src/ogg/COPYING" "$licences/Ogg.txt"
cp "$src/vorbis/COPYING" "$licences/Vorbis.txt"
cp "$src/opus/COPYING" "$licences/Opus.txt"
cp "$src/vvenc/LICENSE.txt" "$licences/VVenC.txt"
cp "$work/build/lame/COPYING" "$licences/LAME.txt"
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

if [ -n "$exe" ] && command -v "${cross}objdump" >/dev/null; then
  echo "== checking Windows DLL imports"
  for name in ffmpeg ffprobe ffplay; do
    dlls="$("${cross}objdump" -p "$out/$name$exe" | awk '/DLL Name:/{print $3}' | tr -d '\r')"
    bad="$(printf '%s\n' "$dlls" | grep -iE '^(lib(gcc|stdc\+\+|winpthread|c\+\+|bz2|freetype|harfbuzz|fribidi|dav1d|x264|brotli|png|iconv|intl)|zlib1|sdl2|msys-)' || true)"
    if [ -n "$bad" ]; then
      echo "$name$exe unexpectedly imports non-system DLL(s):" >&2
      printf '  %s\n' $bad >&2
      exit 1
    fi
  done
fi

# A cross-built program can't run here; verify its architecture instead.
if [ "$cross_darwin" = true ]; then
  for name in ffmpeg ffprobe ffplay; do
    lipo "$out/$name" -verify_arch arm64
  done
elif [ -z "$cross" ]; then
  "$out/ffmpeg$exe" -hide_banner -version
fi
