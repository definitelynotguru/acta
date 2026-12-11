#!/usr/bin/env python3
"""Seed the upstream ActivityWatch oracle server with deterministic local-day fixture data."""
import datetime
import json
import sys
import urllib.error
import urllib.request

BASE = sys.argv[1] if len(sys.argv) > 1 else "http://127.0.0.1:15611"
HOST = sys.argv[2] if len(sys.argv) > 2 else "oracle-host"
FIXED_DATE = datetime.date.fromisoformat(sys.argv[3]) if len(sys.argv) > 3 else datetime.date(2026, 12, 10)
API = BASE.rstrip("/") + "/api/0"

def req(method, path, data=None):
    body = None if data is None else json.dumps(data).encode()
    request = urllib.request.Request(
        API + path,
        data=body,
        method=method,
        headers={"Content-Type": "application/json"},
    )
    try:
        with urllib.request.urlopen(request) as response:
            return response.status
    except urllib.error.HTTPError as err:
        if err.code == 304:
            return err.code
        raise RuntimeError(f"{method} {path}: {err.code} {err.read().decode()[:300]}") from err

def iso(dt):
    return dt.astimezone(datetime.timezone.utc).isoformat().replace("+00:00", "Z")

def event(ts, data):
    return {"timestamp": iso(ts), "duration": 0, "data": data}

def heartbeat(bucket, ts, data, pulsetime):
    return req(
        "POST",
        f"/buckets/{bucket}/heartbeat?pulsetime={pulsetime}",
        event(ts, data),
    )

def delete_bucket(bucket):
    request = urllib.request.Request(API + "/buckets/" + bucket, method="DELETE")
    try:
        urllib.request.urlopen(request).close()
    except urllib.error.HTTPError as err:
        if err.code != 404:
            raise

# Pin the theme instead of depending on the host browser or OS appearance.
# Upstream's default is `auto`, which makes otherwise identical screenshots
# incomparable across light/dark system-theme changes.
req("POST", "/settings/theme", "light")

# The stopwatch page auto-creates this hostless bucket in real upstream use.
# Create it explicitly so a fresh oracle database and a reused one capture the
# same deterministic "seeded/used install" state.
req(
    "POST",
    "/buckets/aw-stopwatch",
    {
        "id": "aw-stopwatch",
        "type": "general.stopwatch",
        "client": "aw-webui",
        "hostname": "unknown",
    },
)

for bucket_id, bucket_type, client in [
    ("aw-watcher-window_" + HOST, "currentwindow", "aw-watcher-window"),
    ("aw-watcher-afk_" + HOST, "afkstatus", "aw-watcher-afk"),
]:
    delete_bucket(bucket_id)
    req(
        "POST",
        "/buckets/" + bucket_id,
        {
            "id": bucket_id,
            "type": bucket_type,
            "client": client,
            "hostname": HOST,
        },
    )

window_specs = [
    ("Code", "activitywatch-rune - main.rs", 62),
    ("Google Chrome", "ActivityWatch documentation", 37),
    ("Figma", "Design review", 27),
    ("Terminal", "cargo test --workspace", 25),
    ("Slack", "#engineering", 22),
    ("Spotify", "Focus playlist", 12),
]

def insert_events(bucket, events):
    return req("POST", f"/buckets/{bucket}/events", events)


def seed_day(day):
    start = datetime.datetime.combine(day, datetime.time()).astimezone()
    cursor = start + datetime.timedelta(hours=7, minutes=30)
    window_events = []
    for app, title, minutes in window_specs:
        window_events.append(
            {
                "timestamp": iso(cursor),
                "duration": minutes * 60,
                "data": {"app": app, "title": title},
            }
        )
        cursor += datetime.timedelta(minutes=minutes + 3)
    insert_events("aw-watcher-window_" + HOST, window_events)

    cursor = start + datetime.timedelta(hours=7)
    afk_events = []
    for _index in range(7):
        afk_events.append(
            {"timestamp": iso(cursor), "duration": 42 * 60, "data": {"status": "not-afk"}}
        )
        cursor += datetime.timedelta(minutes=42)
        afk_events.append(
            {"timestamp": iso(cursor), "duration": 8 * 60, "data": {"status": "afk"}}
        )
        cursor += datetime.timedelta(minutes=8)
    insert_events("aw-watcher-afk_" + HOST, afk_events)

# A fixed date makes versioned oracle screenshots and Rune fixture scenes stable.
# The current local date is also seeded because routes without a date segment
# still render "today".
seed_day(FIXED_DATE)
today = datetime.datetime.now().astimezone().date()
if today != FIXED_DATE:
    seed_day(today)

print(f"seeded oracle fixture at {BASE} for {HOST} on {FIXED_DATE} and today")
