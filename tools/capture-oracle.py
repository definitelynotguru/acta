#!/usr/bin/env python3
"""Capture deterministic upstream webUI oracle screenshots with the installed Chrome."""
import os
import sys
from pathlib import Path

from playwright.sync_api import sync_playwright

OUT = Path(sys.argv[1]) if len(sys.argv) > 1 else Path(__file__).resolve().parents[1] / "docs" / "oracle-screenshots"
BASE = os.environ.get("AW_ORACLE_URL", "http://127.0.0.1:15611").rstrip("/")
CHROME = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
ROUTES = [
    ("home", "#/home"),
    ("activity", "#/activity/oracle-host/day/2026-12-10"),
    ("buckets", "#/buckets"),
    ("timeline", "#/timeline"),
    ("trends", "#/trends"),
    ("query", "#/query"),
    ("settings", "#/settings"),
    ("settings-builder", "#/settings/categorization?builder=open"),
    ("stopwatch", "#/stopwatch"),
    ("search", "#/search"),
    ("timespiral", "#/timespiral"),
    ("graph", "#/graph"),
    ("bucket-detail", "#/buckets/aw-watcher-window_oracle-host"),
    ("report", "#/report"),
    ("alerts", "#/alerts"),
    ("category-builder", "#/category-builder"),
    ("work-report", "#/work-report"),
    ("billing", "#/billing"),
    ("ai-summary", "#/analysis/activity"),
    ("dev", "#/dev"),
    ("not-found", "#/definitely-not-a-route"),
]

OUT.mkdir(parents=True, exist_ok=True)
with sync_playwright() as playwright:
    browser = playwright.chromium.launch(executable_path=CHROME, headless=True)
    # Rune headless captures on the macOS oracle VM are retina-scale (2x).
    # Match that device pixel ratio so text rasterization and geometry are
    # compared at the scale a desktop user actually sees. Set AW_ORACLE_SCALE=1
    # when deliberately producing non-retina reference captures.
    scale = float(os.environ.get("AW_ORACLE_SCALE", "2"))
    context = browser.new_context(viewport={"width": 1280, "height": 900}, device_scale_factor=scale)
    page = context.new_page()
    for name, route in ROUTES:
        page.goto(f"{BASE}/{route}", wait_until="networkidle", timeout=20000)
        page.wait_for_timeout(1000)
        page.screenshot(path=str(OUT / f"{name}.png"), full_page=False)
        print(f"captured {name}")
    browser.close()
