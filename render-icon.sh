#!/bin/sh
set -eu
cd "$(dirname "$0")"
sh bootstrap.sh
TARGET=${CARGO_TARGET_DIR:-target}
cargo build --locked
# Use the same character renderer as the board, at icon resolution.
mkdir -p out/Agentry.iconset
"$TARGET/debug/agentry-desktop" --snap out/icon.png --scene icon --size 256x256 --scale 4
for n in 16 32 128 256 512; do
  sips -z "$n" "$n" out/icon.png --out "out/Agentry.iconset/icon_${n}x${n}.png" >/dev/null
  sips -z "$((n*2))" "$((n*2))" out/icon.png --out "out/Agentry.iconset/icon_${n}x${n}@2x.png" >/dev/null
done
iconutil -c icns out/Agentry.iconset -o Agentry.icns
