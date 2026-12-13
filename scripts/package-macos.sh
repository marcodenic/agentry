#!/bin/sh
# Build and package the Apple Silicon preview locally. Nothing is uploaded.
set -eu
cd "$(dirname "$0")/.."
[ "$(uname -m)" = arm64 ] || { echo "Run on an Apple Silicon Mac." >&2; exit 1; }

PROFILE=release ./build-macos.sh
app=dist/Agentry.app
for binary in Agentry agentry-service; do
  lipo -verify_arch arm64 "$app/Contents/MacOS/$binary"
done

work=$(mktemp -d "$PWD/dist/preview.XXXXXX")
trap 'rm -rf "$work"' EXIT
mkdir "$work/image"
ditto "$app" "$work/image/Agentry.app"
ln -s /Applications "$work/image/Applications"
cp LICENSE "$work/image/LICENSE.txt"
name=Agentry-mac-arm64.dmg
hdiutil create -quiet -volname Agentry -fs HFS+ -format UDZO \
  -srcfolder "$work/image" "$work/$name"
hdiutil verify -quiet "$work/$name"
(
  cd "$work"
  shasum -a 256 "$name" > SHA256SUMS
)
mv "$work/$name" "$work/SHA256SUMS" dist/
echo "Ready for review: dist/$name and dist/SHA256SUMS"
