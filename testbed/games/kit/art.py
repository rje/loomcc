#!/usr/bin/env python3
"""Turns a game's art.txt into graphics for the SNES.

    art.py art.txt OUTDIR

Writes tiles.pic, sprites.pic and font.pic, tiles.pal and sprites.pal, and
art.asm and art.h, which name them for the C code. art.txt has
    colours bg|sprite N  RRGGBB ...      up to 16 colours of palette N
    tile|sprite NAME                     then the picture: 8 or 16 rows of 8 or
                                         16 hex digits, `.` for colour 0
    mode7 NAME N                         8x8, for mode 7, with palette N
A 16x16 tile takes four numbers in a row (T_NAME, +1 right, +2 below); a sprite
of 16x16 is laid out as the PPU wants it. A game can have 32 KB of each at most.
"""
import sys
from pathlib import Path

# 5x7 letters, a byte for each column, from ' ' to '_'.
FONT = """0000000000 00005F0000 0007000700 147F147F14 242A7F2A12 2313086462 3649552250 0005030000
001C224100 0041221C00 14083E0814 08083E0808 0050300000 0808080808 0060600000 2010080402
3E5149453E 00427F4000 4261514946 2141454B31 1814127F10 2745454539 3C4A494930 0171090503
3649494936 064949291E 0036360000 0056360000 0814224100 1414141414 0041221408 0201510906
324979413E 7E1111117E 7F49494936 3E41414122 7F4141221C 7F49494941 7F09090901 3E4149497A
7F0808087F 00417F4100 2040413F01 7F08142241 7F40404040 7F020C027F 7F0408107F 3E4141413E
7F09090906 3E4151215E 7F09192946 4649494931 01017F0101 3F4040403F 1F2040201F 3F4038403F
6314081463 0708700807 6151494543 007F414100 0204081020 0041417F00 0402010204 4040404040""".split()


def tile(rows, planes):
    out = bytearray()
    for pair in range(0, planes, 2):
        for row in rows:
            for p in (pair, pair + 1):
                out.append(sum((c >> p & 1) << (7 - i) for i, c in enumerate(row)))
    return bytes(out)


def colours(table, n):
    out = bytearray()
    for i in range(n * 16):
        c = table.get(i, 0)
        v = (c >> 19 & 31) | (c >> 11 & 31) << 5 | (c >> 3 & 31) << 10
        out += v.to_bytes(2, "little")
    return bytes(out)


def main():
    source, out = Path(sys.argv[1]), Path(sys.argv[2])
    tables = {"bg": {}, "sprite": {}}
    pictures, names, mode7 = [], [], []
    rows = None
    for n, line in enumerate(source.read_text().splitlines(), 1):
        w = line.split("#")[0].split()
        if not w:
            continue
        if w[0] == "colours":
            for i, c in enumerate(w[3:]):
                tables[w[1]][int(w[2]) * 16 + i] = int(c, 16)
        elif w[0] in ("tile", "sprite"):
            rows = []
            pictures.append((w[0], w[1], rows, n))
        elif w[0] == "mode7":
            rows = []
            names.append(f"#define M_{w[1]} {len(mode7)}")
            mode7.append((int(w[2]) * 16, rows))
        else:
            rows.append([0 if c == "." else int(c, 16) for c in w[0]])
    tiles, sheet = [], {}
    x = y = 0
    small = []
    for kind, name, rows, n in pictures:
        size = len(rows)
        if size not in (8, 16) or any(len(r) != size for r in rows):
            sys.exit(f"{source}:{n}: {name} is not 8x8 or 16x16")
        cells = [tile([r[cx:cx + 8] for r in rows[cy:cy + 8]], 4) for cy in range(0, size, 8) for cx in range(0, size, 8)]
        if kind == "tile":
            names.append(f"#define T_{name} {len(tiles)}")
            tiles += cells
        elif size == 16:
            at = y * 16 + x
            names.append(f"#define S_{name} {at}")
            for i, c in zip((0, 1, 16, 17), cells):
                sheet[at + i] = c
            x += 2
            if x == 16:
                x, y = 0, y + 2
        else:
            small.append((name, cells[0]))
    if x:
        y += 2
    for i, (name, c) in enumerate(small):
        names.append(f"#define S_{name} {y * 16 + i}")
        sheet[y * 16 + i] = c
    if len(tiles) > 1024 or max(sheet, default=0) > 511:
        sys.exit(f"{source}: too many pictures")
    blank = bytes(32)
    font = b"".join(
        tile([[int(g[c * 2:c * 2 + 2], 16) >> r & 1 for c in range(5)] + [0] * 3 for r in range(8)], 2) for g in FONT)
    files = {
        "tiles": ("tiles.pic", b"".join(tiles) or blank),
        "colours": ("tiles.pal", colours(tables["bg"], 8)),
        "font": ("font.pic", font),
        "sprites": ("sprites.pic", b"".join(sheet.get(i, blank) for i in range(max(sheet, default=0) + 1))),
        "sprite_colours": ("sprites.pal", colours(tables["sprite"], 8)),
    }
    if mode7:
        files["mode7"] = ("mode7.pic", bytes(c and p + c for p, rows in mode7 for r in rows for c in r))
    asm = ['.include "hdr.asm"', ""]
    head = ["/* written by art.py */", "#ifndef ART_H", "#define ART_H"]
    for name, (file, data) in files.items():
        (out / file).write_bytes(data)
        asm += [f'.section ".art_{name}" superfree', f"art_{name}:", f'.incbin "{out.name}/{file}"', ".ends", ""]
        head += [f"extern const u8 art_{name}[];", f"#define art_{name}_size {len(data)}"]
    (out / "art.asm").write_text("\n".join(asm))
    (out / "art.h").write_text("\n".join(head + names + ["#endif", ""]))


main()
