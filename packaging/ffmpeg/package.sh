#!/usr/bin/env bash
# Builds the FFmpeg package for this system into the ffmpeg folder, ready to commit.
#
#   packaging/ffmpeg/package.sh
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
system="$(uname -s)"

case "$system" in
  Linux)
    # Built on an old distribution on purpose: a program built on a new one needs its newer
    # C library and won't start on older systems.
    command -v docker >/dev/null || { echo "Docker is needed to build the Linux package." >&2; exit 1; }
    docker run --rm --platform linux/amd64 -v "$root:/project" \
      -e OWNER="$(id -u):$(id -g)" ubuntu:22.04 bash -c '
        set -euo pipefail
        export DEBIAN_FRONTEND=noninteractive
        apt-get update
        apt-get install --yes --no-install-recommends ca-certificates curl git g++ make nasm cmake \
          ninja-build pkg-config pipx python3-venv xz-utils libasound2-dev libpulse-dev
        pipx install meson==1.7.0
        export PATH="$HOME/.local/bin:$PATH"
        FFMPEG_WORK=/tmp/work bash /project/packaging/ffmpeg/build.sh /tmp/out
        tar -czf /project/ffmpeg/cutlet-ffmpeg-linux-x86_64.tar.gz -C /tmp/out .
        chown "$OWNER" /project/ffmpeg/cutlet-ffmpeg-linux-x86_64.tar.gz
      '
    exit 0
    ;;
  MINGW* | MSYS*) name=windows-x86_64 ;;
  Darwin)
    case "$(uname -m)" in
      arm64) name=macos-arm64 ;;
      *) name=macos-x86_64 ;;
    esac
    ;;
  *)
    echo "unsupported system: $system" >&2
    exit 1
    ;;
esac

out="$root/packaging/ffmpeg/out"
rm -rf "$out"
bash "$root/packaging/ffmpeg/build.sh" "$out"
tar -czf "$root/ffmpeg/cutlet-ffmpeg-$name.tar.gz" -C "$out" .
echo "Created ffmpeg/cutlet-ffmpeg-$name.tar.gz"
