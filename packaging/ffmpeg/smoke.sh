#!/usr/bin/env bash
# Exercise the actual text renderer and H.264 export, even on a cache hit.
set -euo pipefail
bin="$(cd "${1:?usage: smoke.sh BIN_DIR FONT_FILE}" && pwd)"
ext=""
if [ -f "$bin/ffmpeg.exe" ]; then ext=.exe; fi
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT
cp "${2:?provide a TrueType font}" "$tmp/test.ttf"
(
  cd "$tmp"
  "$bin/ffplay$ext" -version
  # The Cutlet build has no lavfi input device. Feed one black RGB frame instead.
  dd if=/dev/zero of=frame.rgb bs=24576 count=1 2>/dev/null
  "$bin/ffmpeg$ext" -v error -f rawvideo -pixel_format rgb24 -video_size 128x64 \
    -i frame.rgb -vf "drawtext=fontfile=test.ttf:text=Cutlet:fontcolor=white:fontsize=24:x=8:y=8" \
    -frames:v 1 -pix_fmt yuv420p -c:v libx264 test.mp4
  codec="$("$bin/ffprobe$ext" -v error -select_streams v:0 -show_entries stream=codec_name \
    -of default=nw=1:nk=1 test.mp4 | tr -d '\r')"
  test "$codec" = h264
  "$bin/ffmpeg$ext" -v error -i test.mp4 -frames:v 1 -pix_fmt rgb24 -f rawvideo rendered.rgb
  test "$(wc -c <rendered.rgb)" -eq 24576
  if cmp -s frame.rgb rendered.rgb; then
    echo "drawtext produced a blank frame" >&2
    exit 1
  fi
)
