#!/bin/sh
set -eu
cd "$(dirname "$0")"
sh bootstrap.sh
APP="dist/Agentry.app/Contents"
mkdir -p "$APP/MacOS" "$APP/Resources" out
PROFILE=${PROFILE:-release}
TARGET=${CARGO_TARGET_DIR:-target}
if test "$PROFILE" = release; then cargo build --locked --release; else cargo build --locked; fi
cp "$TARGET/$PROFILE/agentry-desktop" "$APP/MacOS/Agentry"
(cd engine && go build -trimpath -ldflags="-s -w" -o ../out/agentry-service .)
cp out/agentry-service "$APP/MacOS/agentry-service"
cp Info.plist "$APP/"
cp .deps/rune/LICENSE "$APP/Resources/Rune-LICENSE"
cp .deps/rune/THIRD_PARTY_NOTICES.md "$APP/Resources/Rune-NOTICES.md"
cp Agentry.icns "$APP/Resources/"
codesign --force --sign - "$APP/MacOS/agentry-service"
codesign --force --sign - dist/Agentry.app
codesign --verify --strict --deep dist/Agentry.app
echo "Built $PWD/dist/Agentry.app"
