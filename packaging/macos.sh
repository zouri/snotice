# Sourced by package.sh after building the native release binary.
app="$stage/SNotice.app"
resources="$app/Contents/Resources"
icons="$stage/SNotice.iconset"
mkdir -p "$app/Contents/MacOS" "$resources/Effects" "$icons"
for size in 16 32 128 256 512; do
    sips -z "$size" "$size" assets/icons/app.png --out "$icons/icon_${size}x${size}.png" >/dev/null
    double=$((size * 2))
    sips -z "$double" "$double" assets/icons/app.png --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$resources/SNotice.icns"
cp assets/icons/menubar_template.png "$resources/menubar.png"
cp assets/icons/menubar_template@2x.png "$resources/menubar@2x.png"
for id in speed dragon royal portal; do
    cp "assets/effects/$id.mov" "$resources/Effects/"
done
cp assets/effects/CREDITS.txt "$resources/Effects/"
cp packaging/macos/Info.plist "$app/Contents/"
plutil -replace CFBundleShortVersionString -string "$version" "$app/Contents/Info.plist"
plutil -replace CFBundleVersion -string "$version" "$app/Contents/Info.plist"
plutil -lint "$app/Contents/Info.plist"
cp "$binary" "$app/Contents/MacOS/"
codesign --force --sign - "$app"
ditto -c -k --keepParent "$app" "$stage/SNotice.zip"
ditto -x -k "$stage/SNotice.zip" "$stage/verify"
verified="$stage/verify/SNotice.app"
codesign --verify --strict "$verified"
check_version "$verified/Contents/MacOS/snotice"
diff -r "$resources" "$verified/Contents/Resources"
archive=SNotice.zip
if [ "${SNOTICE_INSTALLER:-0}" = 1 ]; then
    base="SNotice-$version-macos-$(uname -m)"
    archive="$base.zip"
    mv "$stage/SNotice.zip" "$stage/$archive"
    mkdir "$stage/image"
    ditto "$verified" "$stage/image/SNotice.app"
    ln -s /Applications "$stage/image/Applications"
    hdiutil create -quiet -volname SNotice -srcfolder "$stage/image" -format UDZO "$stage/$base.dmg"
    hdiutil verify "$stage/$base.dmg"
    (cd "$stage" && shasum -a 256 "$base.dmg" > "$base.dmg.sha256")
fi
(cd "$stage" && shasum -a 256 "$archive" > "$archive.sha256")

# Publish only after checking the archive; never merge stale bundle resources.
if [ -e "$dist/SNotice.app" ]; then
    mv "$dist/SNotice.app" "$stage/previous.app"
fi
if ! mv "$app" "$dist/SNotice.app"; then
    if [ -d "$stage/previous.app" ]; then mv "$stage/previous.app" "$dist/SNotice.app"; fi
    exit 1
fi
mv "$stage/$archive" "$stage/$archive.sha256" "$dist/"
echo "$dist/$archive"
if [ "${SNOTICE_INSTALLER:-0}" = 1 ]; then
    mv "$stage/$base.dmg" "$stage/$base.dmg.sha256" "$dist/"
    echo "$dist/$base.dmg"
fi
