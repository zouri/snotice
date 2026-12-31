"""Run inside dbus-run-session, with Xvfb or a headless Wayland compositor."""

from pathlib import Path
import subprocess
import sys
import threading

import dbus.service
from dbus.mainloop.glib import DBusGMainLoop
from gi.repository import GLib


WATCHER = "org.kde.StatusNotifierWatcher"
NOTIFICATIONS = "org.freedesktop.Notifications"


class Watcher(dbus.service.Object):
    items = []

    @dbus.service.method(WATCHER, in_signature="s", out_signature="")
    def RegisterStatusNotifierItem(self, item):
        self.items.append(str(item))

    @dbus.service.method(dbus.PROPERTIES_IFACE, in_signature="ss", out_signature="v")
    def Get(self, interface, name):
        if interface == WATCHER and name == "IsStatusNotifierHostRegistered":
            return dbus.Boolean(True)
        raise dbus.exceptions.DBusException("Unexpected property")


class Notifications(dbus.service.Object):
    received = []

    @dbus.service.method(NOTIFICATIONS, in_signature="susssasa{sv}i", out_signature="u")
    def Notify(self, app, replace, icon, title, body, actions, hints, timeout):
        self.received.append((str(app), str(body)))
        return len(self.received)


def main():
    DBusGMainLoop(set_as_default=True)
    bus = dbus.SessionBus()
    watcher = Watcher(dbus.service.BusName(WATCHER, bus, do_not_queue=True),
                      "/StatusNotifierWatcher")
    notices = Notifications(dbus.service.BusName(NOTIFICATIONS, bus, do_not_queue=True),
                            "/org/freedesktop/Notifications")
    loop = GLib.MainLoop()
    thread = threading.Thread(target=loop.run, daemon=True)
    thread.start()
    compositor = None
    try:
        if sys.argv[2] == "x11":
            compositor = subprocess.Popen(["xcompmgr", "-a"])
        smoke = Path(__file__).resolve().parents[1] / "desktop_smoke.py"
        subprocess.run([sys.executable, smoke, *sys.argv[1:], "--native", "--overlay"],
                       check=True)
        if len(watcher.items) != 1 or notices.received != [("SNotice", "SNotice smoke test")]:
            raise RuntimeError((watcher.items, notices.received))
        print("PASS: one tray registration, one notification, no partial delivery")
    finally:
        if compositor is not None:
            compositor.terminate()
            compositor.wait(timeout=5)
        loop.quit()
        thread.join(timeout=2)


if __name__ == "__main__":
    main()
