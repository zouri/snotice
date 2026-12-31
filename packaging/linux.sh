# Build a native Debian package, including the libraries used by this exact binary.
arch=$(dpkg --print-architecture)
case "$(uname -m):$arch" in
    x86_64:amd64|aarch64:arm64) ;;
    *) echo "Unsupported native Debian architecture: $arch" >&2; exit 1 ;;
esac
name="snotice_${version}_${arch}.deb"
root="$stage/root"
desktop=net.zouri.snotice.desktop
desktop-file-validate "packaging/linux/$desktop"
install -Dm755 "$binary" "$root/usr/bin/snotice"
install -Dm644 "packaging/linux/$desktop" "$root/usr/share/applications/$desktop"
install -Dm644 assets/icons/app.png "$root/usr/share/icons/hicolor/1024x1024/apps/net.zouri.snotice.png"
install -Dm644 assets/effects/CREDITS.txt "$root/usr/share/doc/snotice/CREDITS.txt"
mkdir -p "$stage/debian" "$root/DEBIAN"
# dpkg-shlibdeps reads the source package metadata from the current directory.
printf 'Source: snotice\nMaintainer: SNotice maintainers\n\nPackage: snotice\nArchitecture: any\nDescription: Desktop notification service\n' > "$stage/debian/control"
deps=$(cd "$stage" && dpkg-shlibdeps -O root/usr/bin/snotice)
case "$deps" in
    shlibs:Depends=?*) deps=${deps#shlibs:Depends=} ;;
    *) echo "Could not resolve runtime dependencies" >&2; exit 1 ;;
esac
cat > "$root/DEBIAN/control" <<EOF
Package: snotice
Version: $version
Architecture: $arch
Maintainer: SNotice maintainers
Section: utils
Priority: optional
Depends: $deps, libvulkan1, libxkbcommon-x11-0, sound-theme-freedesktop, xdg-utils, zenity
Description: SNotice desktop notification service
EOF
dpkg-deb --root-owner-group --build "$root" "$stage/$name"
dpkg-deb --extract "$stage/$name" "$stage/verify"
check_version "$stage/verify/usr/bin/snotice"
diff -r "$root/usr" "$stage/verify/usr"
(cd "$stage" && sha256sum "$name" > "$name.sha256")
mv "$stage/$name" "$stage/$name.sha256" "$dist/"
echo "$dist/$name"
