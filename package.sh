#!/bin/sh
set -eu
cd "$(dirname "$0")"
case "$(uname -s)" in
    Darwin) platform=macos ;;
    Linux) platform=linux ;;
    MINGW*|MSYS*) exec pwsh -NoProfile -File packaging/windows.ps1 ;;
    *) echo "Unsupported packaging host" >&2; exit 1 ;;
esac

cargo build --release --locked -p snotice
pkg=$(cargo pkgid --locked -p snotice)
version=${pkg##*#}
version=${version##*@}
binary="${CARGO_TARGET_DIR:-target}/release/snotice"
dist=${SNOTICE_DIST_DIR:-dist}
mkdir -p "$dist"
dist=$(cd "$dist" && pwd)
stage=$(mktemp -d "$dist/.snotice.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT

check_version() {
    actual=$("$1" --version)
    if [ "$actual" != "SNotice $version" ]; then
        echo "Expected SNotice $version, got $actual" >&2
        exit 1
    fi
}
check_version "$binary"
. "./packaging/$platform.sh"
