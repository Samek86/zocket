#!/usr/bin/env python3
"""Compose official screenshots and diff them against zocket.

    python3 tools/screens/compare.py compose [name ...]   # strip + web view -> official.png
    python3 tools/screens/compare.py diff [name ...]      # official vs zocket -> diff.png, results.json

The diff percentage is the share of pixels whose largest channel difference is
more than 32/255. diff.png shows the official screenshot dimmed, with differing
pixels in red.

Needs Pillow and numpy.
"""

from __future__ import annotations

import json
import sys
from pathlib import Path

import numpy as np
from PIL import Image

REPO = Path(__file__).resolve().parents[2]
SCREENS = REPO / "docs" / "screens"
GEOMETRY = Path("/tmp/zocket-screens")
THRESHOLD = 32
SIZE = (1280, 800)


def names(args: list[str]) -> list[str]:
    if args:
        return args
    return sorted(p.name for p in SCREENS.iterdir() if p.is_dir())


def compose(name: str) -> None:
    web = GEOMETRY / f"{name}.web.png"
    if not web.exists():
        print(f"{name}: no web capture")
        return
    strip = Image.open(GEOMETRY / "strip.png").convert("RGB")
    page = Image.open(web).convert("RGB")
    out = Image.new("RGB", SIZE, "white")
    out.paste(strip, (0, 0))
    out.paste(page, (strip.width, 0))
    out.save(SCREENS / name / "official.png", optimize=True)
    print(f"{name}: official.png")


def diff(name: str) -> float | None:
    folder = SCREENS / name
    official = folder / "official.png"
    zocket = folder / "zocket.png"
    if not official.exists() or not zocket.exists():
        return None
    a = np.asarray(Image.open(official).convert("RGB").resize(SIZE), dtype=np.int16)
    b = np.asarray(Image.open(zocket).convert("RGB").resize(SIZE), dtype=np.int16)
    mask = np.abs(a - b).max(axis=2) > THRESHOLD
    percent = float(mask.mean() * 100.0)
    view = (a * 0.35 + 255 * 0.65).astype(np.uint8)
    view[mask] = (230, 30, 30)
    Image.fromarray(view).save(folder / "diff.png", optimize=True)
    side = Image.new("RGB", (SIZE[0] * 2 + 16, SIZE[1]), "white")
    side.paste(Image.open(official).convert("RGB").resize(SIZE), (0, 0))
    side.paste(Image.open(zocket).convert("RGB").resize(SIZE), (SIZE[0] + 16, 0))
    side.save(GEOMETRY / f"{name}.side.png", optimize=True)
    return percent


def main(argv: list[str]) -> int:
    if not argv or argv[0] not in {"compose", "diff"}:
        print(__doc__)
        return 2
    command, rest = argv[0], argv[1:]
    if command == "compose":
        for name in names(rest):
            compose(name)
        return 0
    results_path = SCREENS / "results.json"
    results = json.loads(results_path.read_text()) if results_path.exists() else {}
    for name in names(rest):
        percent = diff(name)
        if percent is None:
            print(f"{name}: missing official.png or zocket.png")
            continue
        results[name] = round(percent, 2)
        print(f"{name}: {percent:.2f}%")
    results_path.write_text(json.dumps(dict(sorted(results.items())), indent=2) + "\n")
    return 0


if __name__ == "__main__":
    raise SystemExit(main(sys.argv[1:]))
