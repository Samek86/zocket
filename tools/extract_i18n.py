#!/usr/bin/env python3
"""Copy the 0.74.3 i18n strings zocket uses into crates/zocket-ui/i18n/.

    git clone --depth 1 --branch 0.74.3 https://github.com/RocketChat/Rocket.Chat.git /tmp/Rocket.Chat
    python3 tools/extract_i18n.py --source /tmp/Rocket.Chat

Every string literal in the UI and protocol sources that is a key of the
0.74.3 en.i18n.json is kept, with its en and ja values.
"""

from __future__ import annotations

import argparse
import json
import re
from pathlib import Path

REPO = Path(__file__).resolve().parents[1]
SOURCES = [
    REPO / "crates" / "zocket-ui" / "ui",
    REPO / "crates" / "zocket-ui" / "src",
    REPO / "crates" / "zocket-protocol" / "src",
]
# A key may contain spaces (`OAuth Apps`, the admin nav label).
LITERAL = re.compile(r'"([A-Za-z0-9_\-.]+(?: [A-Za-z0-9_\-.]+)*)"')


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--source", required=True, type=Path)
    args = parser.parse_args()
    folder = args.source / "packages" / "rocketchat-i18n" / "i18n"
    en = json.loads((folder / "en.i18n.json").read_text())
    ja = json.loads((folder / "ja.i18n.json").read_text())
    used: set[str] = set()
    for root in SOURCES:
        for path in root.rglob("*"):
            if path.suffix in {".rs", ".slint"}:
                used.update(key for key in LITERAL.findall(path.read_text()) if key in en)
    out = REPO / "crates" / "zocket-ui" / "i18n"
    out.mkdir(parents=True, exist_ok=True)
    for name, table in (("en", en), ("ja", ja)):
        subset = {key: table[key] for key in sorted(used) if key in table}
        (out / f"{name}.json").write_text(json.dumps(subset, ensure_ascii=False, indent=1) + "\n")
        print(f"{name}: {len(subset)} strings")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
