#!/bin/sh
# Render the built-in sample projects without connecting to a running service.
set -eu
cd "$(dirname "$0")/.."
command -v ffmpeg >/dev/null || { echo "Install ffmpeg to record the tour." >&2; exit 1; }
./bootstrap.sh
cargo build --locked
app="${CARGO_TARGET_DIR:-target}/debug/agentry-desktop"
media=docs/media
mkdir -p "$media"
AGENTRY_DATA=$(mktemp -d "${TMPDIR:-/tmp}/agentry-media.XXXXXX")
export AGENTRY_DATA
trap 'rm -rf "$AGENTRY_DATA"' EXIT
"$app" --scene board --size 490x760 --snap "$media/board.png" --at 0.5 --scale 2
for scene in pair bot-editor; do
  "$app" --scene "$scene" --snap "$media/$scene.png" --at 0.5 --scale 2
done
"$app" --scene ambient --size 1280x800 --scale 1 --at 0.5 --snap "$media/ambient.png"
"$app" --scene tour --realtime --script scripts/tour.json --pointer --video "$AGENTRY_DATA/tour.mp4" \
  --duration 19 --fps 30 --scale 2 --crf 16 --size 490x760
mv "$AGENTRY_DATA/tour.mp4" "$media/tour.mp4"
