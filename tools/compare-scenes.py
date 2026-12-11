#!/usr/bin/env python3
"""Compare paired upstream-oracle and Rune scene screenshots.

Usage: .venv-tools/bin/python tools/compare-scenes.py docs/oracle-screenshots /tmp/aw-rune-scenes /tmp/aw-visual-report
"""
import json
import sys
from pathlib import Path

from PIL import Image, ImageChops


def compare(oracle_path: Path, rune_path: Path, diff_path: Path):
    oracle = Image.open(oracle_path).convert("RGB")
    rune = Image.open(rune_path).convert("RGB")
    result = {
        "oracle": str(oracle_path),
        "rune": str(rune_path),
        "oracle_size": list(oracle.size),
        "rune_size": list(rune.size),
    }
    if rune.size == (oracle.width * 2, oracle.height * 2):
        rune = rune.resize(oracle.size, Image.Resampling.LANCZOS)
        result["rune_normalized_from"] = [oracle.width * 2, oracle.height * 2]
    elif oracle.size != rune.size:
        result.update(error="size-mismatch", diff_ratio=1.0, mean_channel_error=255.0)
        return result
    diff = ImageChops.difference(oracle, rune)
    pixels = list(diff.getdata())
    total = len(pixels)
    changed = sum(1 for r, g, b in pixels if max(r, g, b) > 8)
    mean_error = sum(sum(p) for p in pixels) / (total * 3)
    result.update(
        diff_ratio=changed / total,
        mean_channel_error=mean_error,
    )
    # Amplify deltas for human review, then tint changed regions over the oracle capture.
    mask = diff.convert("L").point(lambda v: 255 if v > 8 else 0)
    red = Image.new("RGB", oracle.size, (255, 0, 80))
    annotated = Image.blend(oracle, red, 0.55)
    annotated.paste(oracle, (0, 0), mask.point(lambda v: 0 if v else 255))
    side = Image.new("RGB", (oracle.width * 2 + 12, oracle.height), (240, 240, 240))
    side.paste(oracle, (0, 0))
    side.paste(rune, (oracle.width + 12, 0))
    diff_path.parent.mkdir(parents=True, exist_ok=True)
    side.save(diff_path)
    result["comparison_image"] = str(diff_path)
    return result


def main():
    oracle_dir = Path(sys.argv[1])
    rune_dir = Path(sys.argv[2])
    out_dir = Path(sys.argv[3])
    rows = []
    for oracle in sorted(oracle_dir.glob("*.png")):
        rune = rune_dir / oracle.name
        row = {"scene": oracle.stem}
        if not rune.exists():
            row.update(error="missing-rune-scene", diff_ratio=1.0, mean_channel_error=255.0)
        else:
            row.update(compare(oracle, rune, out_dir / f"{oracle.stem}-compare.png"))
        rows.append(row)
    out_dir.mkdir(parents=True, exist_ok=True)
    payload = {"rows": rows}
    (out_dir / "report.json").write_text(json.dumps(payload, indent=2))
    lines = ["# Visual oracle comparison", "", "| Scene | Changed pixels | Mean channel error |", "|---|---:|---:|"]
    for row in rows:
        lines.append(
            f"| {row['scene']} | {row.get('diff_ratio', 1.0):.2%} | {row.get('mean_channel_error', 255.0):.2f} |"
        )
    (out_dir / "report.md").write_text("\n".join(lines) + "\n")
    print(json.dumps(payload, indent=2))


if __name__ == "__main__":
    main()
