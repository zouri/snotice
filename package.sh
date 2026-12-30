#!/bin/sh
set -eu
cd "$(dirname "$0")"
cargo build --release --locked
app="dist/SNotice.app"
resources="$app/Contents/Resources"
icons="target/SNotice.iconset"
mkdir -p "$app/Contents/MacOS" "$resources" "$icons"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/icons/app.png --out "$icons/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" assets/icons/app.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$resources/SNotice.icns"
cp assets/icons/menubar_template.png "$resources/menubar.png"
cp assets/icons/menubar_template@2x.png "$resources/menubar@2x.png"
mkdir -p "$resources/Effects"
cp assets/effects/*.mov assets/effects/CREDITS.txt "$resources/Effects/"
cp Info.plist "$app/Contents/"
cp "${CARGO_TARGET_DIR:-target}/release/snotice" "$app/Contents/MacOS/"
codesign --force --sign - "$app"
codesign --verify --strict "$app"
# Refresh the bundle timestamp when rebuilding in place so Finder sees icon changes.
touch "$app"
ditto -c -k --keepParent "$app" dist/SNotice.zip
du -sk "$app"
stat -f '%z %N' "$app/Contents/MacOS/snotice" dist/SNotice.zip
