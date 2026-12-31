"""macOS: python3 tests/macos/resident_bench.py before/SNotice.app after/SNotice.app"""

import ctypes
import http.client
import os
from pathlib import Path
import socket
import statistics
import subprocess
import sys
import tempfile
import time


def memory(pid):
    # Darwin rusage_info_v0: 16-byte UUID followed by ten uint64_t fields.
    usage = (ctypes.c_uint64 * 12)()
    if ctypes.CDLL(None).proc_pid_rusage(pid, 0, ctypes.byref(usage)):
        raise RuntimeError("proc_pid_rusage failed")
    return usage[8] / 2**20, usage[9] / 2**20


def trial(app, idle):
    with tempfile.TemporaryDirectory() as tmp:
        with socket.socket() as sock:
            sock.bind(("127.0.0.1", 0))
            port = sock.getsockname()[1]
        env = dict(os.environ, SNOTICE_BIND=f"127.0.0.1:{port}",
                   SNOTICE_CONFIG=f"{tmp}/config.json", SNOTICE_ALLOW="127.0.0.1")
        binary = Path(app) / "Contents/MacOS/snotice"
        start = time.perf_counter()
        proc = subprocess.Popen([binary], env=env)
        try:
            while proc.poll() is None and time.perf_counter() - start < 8:
                conn = http.client.HTTPConnection("127.0.0.1", port, timeout=3)
                try:
                    conn.request("GET", "/api/status")
                    response = conn.getresponse()
                    response.read()
                    if response.status != 200:
                        raise RuntimeError(response.status)
                    ms = (time.perf_counter() - start) * 1000
                    break
                except ConnectionRefusedError:
                    time.sleep(0.001)
                finally:
                    conn.close()
            else:
                raise RuntimeError(f"{app} did not become ready")
            time.sleep(idle)
            return ms, *memory(proc.pid)
        finally:
            if proc.poll() is None:
                proc.terminate()
            proc.wait(timeout=5)


def main(before, after):
    apps = [before, after]
    rows = [[], []]
    print("app,ready_ms,rss_MiB,physical_footprint_MiB", flush=True)
    for app in apps:
        trial(app, 1)
    for idx in [0, 1, 1, 0] * 4:
        row = trial(apps[idx], 3)
        rows[idx].append(row)
        print(apps[idx], *row, sep=",", flush=True)
    for app, samples in zip(apps, rows):
        print(f"{app} median", *map(statistics.median, zip(*samples)), sep=",", flush=True)
    for app in apps:
        print(f"{app} 30s", *trial(app, 30), sep=",", flush=True)


if __name__ == "__main__":
    main(*sys.argv[1:])
