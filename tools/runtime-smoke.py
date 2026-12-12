#!/usr/bin/env python3
"""Run an isolated server plus native watchers briefly and summarize real captured events."""
import argparse
import json
import os
import signal
import socket
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def free_port():
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


def request_json(url):
    with urllib.request.urlopen(url, timeout=3) as response:
        return json.load(response)


def wait_for_server(base, process, timeout=15):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            return False
        try:
            request_json(base + "/api/0/info")
            return True
        except (OSError, urllib.error.URLError):
            time.sleep(0.15)
    return False


def exe(name):
    suffix = ".exe" if os.name == "nt" else ""
    return str(ROOT / "target" / "debug" / f"{name}{suffix}")


def spawn(command, log_path):
    log = open(log_path, "wb")
    kwargs = {}
    if os.name == "nt":
        # A targeted CTRL_BREAK event requires each child to lead its own
        # console process group. CTRL_C cannot be targeted this way on Windows.
        kwargs["creationflags"] = subprocess.CREATE_NEW_PROCESS_GROUP
    return subprocess.Popen(command, stdout=log, stderr=subprocess.STDOUT, **kwargs), log


def stop_process(process, sig=None, timeout=8):
    if process.poll() is not None:
        return process.returncode
    try:
        if sig is not None and os.name == "nt":
            process.send_signal(signal.CTRL_BREAK_EVENT)
        elif sig is not None:
            process.send_signal(sig)
        else:
            process.terminate()
    except ProcessLookupError:
        return process.returncode
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if process.poll() is not None:
            return process.returncode
        time.sleep(0.1)
    process.kill()
    return process.wait(timeout=3)


def read_text(path):
    try:
        return Path(path).read_text(errors="replace")
    except OSError:
        return ""


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--seconds", type=float, default=12.0)
    args = parser.parse_args()

    port = free_port()
    base = f"http://127.0.0.1:{port}"
    tmp = Path(tempfile.mkdtemp(prefix="acta-runtime-smoke-"))
    logs = {}
    processes = []
    handles = []

    server, log = spawn(
        [
            exe("aw-server"),
            "--testing",
            "--host",
            "127.0.0.1",
            "--port",
            str(port),
            "--dbpath",
            str(tmp / "server.db"),
            "--no-legacy-import",
        ],
        tmp / "server.log",
    )
    processes.append(("server", server))
    handles.append(log)

    result = {
        "base": base,
        "tmp": str(tmp),
        "server_ready": wait_for_server(base, server),
        "watchers": {},
        "buckets": {},
        "passed": False,
        "shutdown_method": "ctrl-break" if os.name == "nt" else "posix-signal",
    }
    if not result["server_ready"]:
        result["error"] = "server did not become ready"
    else:
        watchers = {
            "window": [
                exe("aw-watcher-window"),
                "--testing",
                "--host",
                "127.0.0.1",
                "--port",
                str(port),
                "--poll-time",
                "1",
            ],
            "afk": [
                exe("aw-watcher-afk"),
                "--testing",
                "--host",
                "127.0.0.1",
                "--port",
                str(port),
                "--timeout",
                "30",
                "--poll-time",
                "1",
            ],
            "input": [
                exe("aw-watcher-input"),
                "--testing",
                "--host",
                "127.0.0.1",
                "--port",
                str(port),
            ],
        }
        watcher_processes = {}
        for name, command in watchers.items():
            process, handle = spawn(command, tmp / f"{name}.log")
            watcher_processes[name] = process
            processes.append((name, process))
            handles.append(handle)

        time.sleep(max(args.seconds, 1.0))
        for name, process in watcher_processes.items():
            # AFK/input use SIGINT as their graceful interrupt path. The macOS
            # window watcher treats either signal as process termination, but
            # its helper performs direct delivery rather than owning this queue.
            code = stop_process(process, signal.SIGINT, timeout=10)
            result["watchers"][name] = {"exit": code}

        # Let queue workers finish delivery before reading the database.
        time.sleep(1.5)
        try:
            buckets = request_json(base + "/api/0/buckets/")
        except Exception as err:  # noqa: BLE001 - report rather than hide an environment failure
            result["error"] = f"could not read buckets: {err}"
        else:
            for kind, prefix in [
                ("window", "aw-watcher-window_"),
                ("afk", "aw-watcher-afk_"),
                ("input", "aw-watcher-input_"),
            ]:
                matches = sorted(key for key in buckets if key.startswith(prefix))
                bucket = {"created": bool(matches), "events": 0, "ids": matches}
                if matches:
                    try:
                        events = request_json(
                            base + f"/api/0/buckets/{matches[0]}/events?limit=-1"
                        )
                        bucket["events"] = len(events)
                        if events:
                            bucket["first_data"] = events[0].get("data", {})
                    except Exception as err:  # noqa: BLE001
                        bucket["error"] = str(err)
                result["buckets"][kind] = bucket

    for name, process in reversed(processes):
        if process.poll() is None:
            result.setdefault("stopped_at_end", []).append(name)
            stop_process(process, signal.SIGTERM, timeout=5)
    for handle in handles:
        handle.close()

    for name in ["server", "window", "afk", "input"]:
        text = read_text(tmp / f"{name}.log")
        result.setdefault("log_tails", {})[name] = "\n".join(text.splitlines()[-12:])
        if name == "window" and (
            "not trusted" in text.lower() or "accessibility" in text.lower()
        ):
            result["window_permission_note"] = (
                "macOS accessibility/screen-recording permission appears incomplete in this environment"
            )

    buckets = result.get("buckets", {})
    result["passed"] = bool(
        result["server_ready"]
        and buckets.get("afk", {}).get("created")
        and buckets.get("input", {}).get("created")
        and buckets.get("afk", {}).get("events", 0) > 0
        and buckets.get("input", {}).get("events", 0) > 0
    )
    print(json.dumps(result, indent=2, sort_keys=True))
    return 0 if result["passed"] else 1


if __name__ == "__main__":
    sys.exit(main())
