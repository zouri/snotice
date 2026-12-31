#!/bin/sh
set -eu
binary=${1:-target/debug/snotice}
XDG_RUNTIME_DIR=$(mktemp -d)
export XDG_RUNTIME_DIR
unset WAYLAND_DISPLAY
trap 'if [ -n "${pid:-}" ]; then kill "$pid" 2>/dev/null || true; wait "$pid" || true; fi; rm -rf "$XDG_RUNTIME_DIR"' EXIT

dbus-run-session -- /usr/bin/python3 tests/linux/session.py "$binary" x11

export WAYLAND_DISPLAY=snotice-test
# GPUI requires a wl_seat, which Weston's headless backend does not supply.
weston --backend=x11-backend.so --renderer=pixman --socket="$WAYLAND_DISPLAY" --idle-time=0 &
pid=$!
for i in $(seq 1 100); do
    [ ! -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY" ] || break
    kill -0 "$pid"
    sleep 0.1
done
test -S "$XDG_RUNTIME_DIR/$WAYLAND_DISPLAY"
env -u DISPLAY dbus-run-session -- /usr/bin/python3 tests/linux/session.py "$binary" wayland
