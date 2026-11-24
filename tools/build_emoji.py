#!/usr/bin/env python3
"""Build the emojione 2.2.7 atlas zocket scales at draw time.

Rocket.Chat 0.74.3 renders `emojione:emojione@2.2.6` through
`packages/rocketchat-emoji-emojione/client/sprites.css` (a 43x43 sheet of
65px cells, displayed at 22px / 44px jumbo). The browser scales the 65px
cell with a smooth filter. This script keeps each cell at that 65px source
size so zocket can Lanczos-scale to the physical pixel size. It writes:

    crates/zocket-ui/emoji/atlas.png
    crates/zocket-ui/emoji/index.bin

Inputs (downloaded once, not committed):

    npm emojione 2.2.7  assets/sprites/emojione.sprites.png
                        lib/js/emojione.js
    Rocket.Chat 0.74.3  packages/rocketchat-emoji-emojione/lib/emojiPicker.js
                        packages/rocketchat-emoji-emojione/client/sprites.css

The index is little-endian:

    magic b"ZEM1"
    u16 tile
    u16 grid
    u32 name_count
        u8 name_len, name bytes, u8 col, u8 row, u8 flags
        flags bit0 = listed in a picker category, bit1 = skin-tone base
    u8 category_count
        u8 id_len, id bytes, u16 count, u16 name_index...
    u32 unicode_count
        u8 utf8_len, utf8 bytes, u16 name_index
"""

from __future__ import annotations

import io
import re
import struct
import urllib.request
from pathlib import Path

from PIL import Image

ROOT = Path(__file__).resolve().parents[1]
OUT = ROOT / "crates" / "zocket-ui" / "emoji"
# Source cell. Draw time scales this to 22px, 44px jumbo, or 22px * DPI.
TILE = 65
CELL = 65
GRID = 43

EMOJI_TGZ = "https://registry.npmjs.org/emojione/-/emojione-2.2.7.tgz"
RC = "https://raw.githubusercontent.com/RocketChat/Rocket.Chat/0.74.3"
PICKER = f"{RC}/packages/rocketchat-emoji-emojione/lib/emojiPicker.js"
SPRITES = f"{RC}/packages/rocketchat-emoji-emojione/client/sprites.css"


def fetch(url: str) -> bytes:
    print("fetch", url)
    with urllib.request.urlopen(url, timeout=120) as response:
        return response.read()


def sprite_png() -> Image.Image:
    import tarfile

    cache = Path("/tmp/emojione/package/assets/sprites/emojione.sprites.png")
    if not cache.exists():
        blob = fetch(EMOJI_TGZ)
        with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as tar:
            member = tar.extractfile("package/assets/sprites/emojione.sprites.png")
            cache.parent.mkdir(parents=True, exist_ok=True)
            cache.write_bytes(member.read())
    return Image.open(cache).convert("RGBA")


def emojione_js() -> str:
    cache = Path("/tmp/emojione/package/lib/js/emojione.js")
    if not cache.exists():
        blob = fetch(EMOJI_TGZ)
        import tarfile

        with tarfile.open(fileobj=io.BytesIO(blob), mode="r:gz") as tar:
            member = tar.extractfile("package/lib/js/emojione.js")
            cache.parent.mkdir(parents=True, exist_ok=True)
            cache.write_bytes(member.read())
    return cache.read_text(encoding="utf-8", errors="replace")


def positions(css: str) -> dict[str, tuple[int, int]]:
    found = re.findall(
        r"\.emojione-([0-9a-f-]+) \{\s*background-position: ([0-9.]+)% ([0-9.]+)%;",
        css,
    )
    out = {}
    for name, x, y in found:
        col = int(round(float(x) * (GRID - 1) / 100))
        row = int(round(float(y) * (GRID - 1) / 100))
        out[name] = (col, row)
    return out


def categories(js: str) -> list[tuple[str, list[str]]]:
    out = []
    for match in re.finditer(r"\t([a-z0-9_]+): \[([^\]]*)\]", js):
        names = re.findall(r"'([^']+)'", match.group(2))
        out.append((match.group(1), names))
    return out


def tone_bases(js: str) -> set[str]:
    return set(re.findall(r"^\t([a-z0-9_]+): 1,", js, re.M))


def shortcodes(js: str) -> list[tuple[str, str, list[str]]]:
    """`(shortname without colons, fname, unicode hex sequences)`."""
    pattern = re.compile(r'"(:[^"]+:)":\{"unicode":\[([^\]]*)\],"fname":"([^"]+)"')
    out = []
    for short, unicode_field, fname in pattern.findall(js):
        name = short.strip(":")
        seqs = re.findall(r'"([0-9a-f-]+)"', unicode_field)
        out.append((name, fname, seqs))
    return out


def unicode_string(seq: str) -> str:
    chars = []
    for part in seq.split("-"):
        if not part:
            continue
        chars.append(chr(int(part, 16)))
    return "".join(chars)


def without_fe0f(text: str) -> str:
    return text.replace("\ufe0f", "")


def main() -> None:
    sheet = sprite_png()
    css = Path("/tmp/rc0743/sprites.css")
    if css.exists():
        sprites = css.read_text(encoding="utf-8", errors="replace")
    else:
        sprites = fetch(SPRITES).decode("utf-8", "replace")
    picker = fetch(PICKER).decode("utf-8", "replace")
    listing = emojione_js()

    pos = positions(sprites)
    codes = shortcodes(listing)
    cats = categories(picker)
    tones = tone_bases(picker)
    print(f"sprites {len(pos)} shortcodes {len(codes)} categories {len(cats)} tones {len(tones)}")

    # fname -> (col, row) for every shortcode we can place
    placed: dict[str, tuple[int, int]] = {}
    atlas = Image.new("RGBA", (GRID * TILE, GRID * TILE), (0, 0, 0, 0))
    for fname, (col, row) in pos.items():
        if not (0 <= col < GRID and 0 <= row < GRID):
            continue
        x = min(col * CELL, sheet.width - 1)
        y = min(row * CELL, sheet.height - 1)
        cell = sheet.crop((x, y, min(x + CELL, sheet.width), min(y + CELL, sheet.height)))
        if cell.size != (TILE, TILE):
            fitted = Image.new("RGBA", (TILE, TILE), (0, 0, 0, 0))
            fitted.paste(cell, (0, 0))
            cell = fitted
        atlas.paste(cell, (col * TILE, row * TILE))
        placed[fname] = (col, row)

    # name -> index. First shortcode for a fname is the canonical one if flagged,
    # but every alias is its own entry pointing at the same cell.
    names: list[tuple[str, int, int, int]] = []
    by_name: dict[str, int] = {}
    listed: set[str] = set()
    for _cat, items in cats:
        listed.update(items)

    for name, fname, _seqs in codes:
        cell = placed.get(fname)
        if cell is None or name in by_name:
            continue
        flags = 0
        if name in listed:
            flags |= 1
        if name in tones:
            flags |= 2
        by_name[name] = len(names)
        names.append((name, cell[0], cell[1], flags))

    # Picker order matches 0.74.3 package insertion: recent, custom rocket, then emojione.
    cat_index: list[tuple[str, list[int]]] = [("recent", []), ("rocket", [])]
    # 0.74.3's picker list uses a few shortcodes emojione 2.2.7 spells differently.
    aliases = {
        "large_blue_circle": "blue_circle",
        "asterisk_symbol": "asterisk",
        "pound_symbol": "hash",
        "digit_zero": "zero",
        "digit_one": "one",
        "digit_two": "two",
        "digit_three": "three",
        "digit_four": "four",
        "digit_five": "five",
        "digit_six": "six",
        "digit_seven": "seven",
        "digit_eight": "eight",
        "digit_nine": "nine",
    }
    for alias, canonical in aliases.items():
        if alias in by_name or canonical not in by_name:
            continue
        _name, col, row, flags = names[by_name[canonical]]
        by_name[alias] = len(names)
        names.append((alias, col, row, flags | 1))

    missing = []
    for cat, items in cats:
        idxs = []
        for item in items:
            idx = by_name.get(item)
            if idx is None:
                missing.append((cat, item))
                continue
            idxs.append(idx)
        cat_index.append((cat, idxs))
    print(f"names {len(names)} missing category entries {len(missing)}")
    if missing[:8]:
        print(" missing sample", missing[:8])

    unicode_map: list[tuple[str, int]] = []
    seen_uni: set[str] = set()
    for name, fname, seqs in codes:
        idx = by_name.get(name)
        if idx is None:
            continue
        keys = []
        for seq in seqs:
            keys.append(unicode_string(seq))
        keys.append(unicode_string(fname))
        for key in keys:
            if not key or ord(key[0]) < 128:
                continue
            for variant in (key, without_fe0f(key)):
                if variant and variant not in seen_uni:
                    seen_uni.add(variant)
                    unicode_map.append((variant, idx))
    print(f"unicode keys {len(unicode_map)}")

    OUT.mkdir(parents=True, exist_ok=True)
    atlas_path = OUT / "atlas.png"
    atlas.save(atlas_path, optimize=True, compress_level=9)
    print("atlas", atlas_path.stat().st_size, atlas.size)

    buf = bytearray()
    buf += b"ZEM1"
    buf += struct.pack("<HH", TILE, GRID)
    buf += struct.pack("<I", len(names))
    for name, col, row, flags in names:
        raw = name.encode("utf-8")
        if len(raw) > 255:
            raise SystemExit(f"name too long {name}")
        buf += struct.pack("<B", len(raw))
        buf += raw
        buf += struct.pack("<BBB", col, row, flags)
    buf += struct.pack("<B", len(cat_index))
    for cat, idxs in cat_index:
        raw = cat.encode("utf-8")
        buf += struct.pack("<B", len(raw))
        buf += raw
        buf += struct.pack("<H", len(idxs))
        for idx in idxs:
            buf += struct.pack("<H", idx)
    buf += struct.pack("<I", len(unicode_map))
    for text, idx in unicode_map:
        raw = text.encode("utf-8")
        if len(raw) > 255:
            continue
        buf += struct.pack("<B", len(raw))
        buf += raw
        buf += struct.pack("<H", idx)
    index_path = OUT / "index.bin"
    index_path.write_bytes(buf)
    print("index", index_path.stat().st_size)

    # A short strip of the people category for a visual check.
    people = next(items for cat, items in cat_index if cat == "people")
    strip = Image.new("RGBA", (TILE * 16, TILE), (255, 255, 255, 255))
    for i, idx in enumerate(people[:16]):
        _name, col, row, _flags = names[idx]
        strip.paste(atlas.crop((col * TILE, row * TILE, (col + 1) * TILE, (row + 1) * TILE)), (i * TILE, 0))
    strip.save("/tmp/emoji-people-strip.png")
    print("people0", names[people[0]][0], "cell", names[people[0]][1], names[people[0]][2])


if __name__ == "__main__":
    main()
