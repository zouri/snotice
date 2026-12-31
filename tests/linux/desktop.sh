#!/bin/sh
set -eu
binary=${1:-target/debug/snotice}
XDG_RUNTIME_DIR=$(mktemp -d)
export XDG_RUNTIME_DIR
unset WAYLAND_DISPLAY DISPLAY
trap 'if [ -n "${pid:-}" ]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; fi; rm -rf "$XDG_RUNTIME_DIR"' EXIT

xvfb-run -a dbus-run-session -- /usr/bin/python3 tests/linux/session.py "$binary" x11

export WAYLAND_DISPLAY=snotice-test
weston --backend=headless-backend.so --socket="$WAYLAND_DISPLAY" --idle-time=0 &
pid=$!
for i in $(seq 1 100); do
    [ ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ] || break
    kill -0 "$pid"
    sleep 0.1
done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
dbus-run-session -- /usr/bin/python3 tests/linux/session.py "$binary" wayland
