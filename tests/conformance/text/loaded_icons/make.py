"""Writes the small fonts of icon_of_loaded_fonts.qml: the same private character in each, as a square of its own width,
and different letters beside it."""
import pathlib
import struct

# No installed font has it: those of icons fill all of the first private block, and most of the second.
ICON = (0x10f09b, 0x10f09b)
LATIN = [(65, 90), (97, 122)]
FONTS = dict(Icons=(1500, [ICON]), MoreIcons=(2000, [ICON]),
             Letters=(3000, [*LATIN, ICON]), MoreLetters=(3500, [*LATIN, ICON]),
             Latin=(4000, [*LATIN, (192, 255), ICON]), Ascii=(4500, [(33, 126), ICON]), Whole=(5000, [(33, 126), (160, 383), ICON]))


def wide(ranges):
    """A character map that also reaches beyond the first 65536."""
    groups = [(c, 1 if c == 32 else 2) for a, b in ranges for c in range(a, b + 1)]
    body = b''.join(struct.pack('>III', c, c, glyph) for c, glyph in groups)
    return struct.pack('>HHHHIHHIII', 0, 1, 3, 10, 12, 12, 0, 16 + len(body), 0, len(groups)) + body


def packed(name, tables, names=()):
    text = [(i, s.encode('utf-16-be')) for i, s in [(1, name), (2, 'Regular'), (4, name), (6, name), *names]]
    records, held = b'', b''
    for i, s in text:
        records += struct.pack('>HHHHHH', 3, 1, 0x409, i, len(s), len(held))
        held += s
    tables |= {
        b'head': struct.pack('>IIIIHH', 0x10000, 0x10000, 0, 0x5f0f3cf5, 3, 1000) + bytes(16)
        + struct.pack('>hhhhHHhhh', 50, 0, 750, 700, 0, 8, 2, 1, 0),
        b'maxp': struct.pack('>IH', 0x10000, 3) + struct.pack('>13H', 4, 1, 0, 0, 1, 0, 0, 0, 0, 0, 0, 0, 0),
        b'name': struct.pack('>HHH', 0, len(text), 6 + len(records)) + records + held,
        b'post': struct.pack('>IIhhIIIII', 0x30000, 0, -100, 50, 0, 0, 0, 0, 0),
    }
    out = struct.pack('>IHHHH', 0x10000, len(tables), 128, 3, len(tables) * 16 - 128)
    at, data = 12 + 16 * len(tables), b''
    for tag, t in sorted(tables.items()):
        padded = t + bytes(-len(t) % 4)
        total = sum(struct.unpack(f'>{len(padded) // 4}I', padded)) & 0xffffffff
        out += tag + struct.pack('>III', total, at + len(data), len(t))
        data += padded
    return out + data


def font(name, advance, ranges, more={}, names=[]):
    glyph = struct.pack('>hhhhhHH', 1, 50, 0, 750, 700, 3, 0) + bytes([1] * 4)
    glyph += struct.pack('>hhhh', 50, 0, 700, 0) + struct.pack('>hhhh', 0, 700, 0, -700)
    ranges = [(32, 32), *ranges]
    every = ranges
    ranges = [r for r in ranges if r[1] < 0xffff]
    # Glyph 0 stands for what is missing, 1 is the space, and all others are glyph 2.
    n = len(ranges) + 1
    ids, offsets = [], []
    for i, (a, b) in enumerate(ranges):
        offsets.append(2 * (n - i + len(ids)))
        ids += [1 if a == 32 else 2] * (b - a + 1)
    pack = lambda values: struct.pack(f'>{len(values)}H', *values)
    body = struct.pack('>HHHH', n * 2, 4, 1, 2) + pack([b for _, b in ranges] + [0xffff]) + b'\0\0'
    body += pack([a for a, _ in ranges] + [0xffff]) + pack([0] * (n - 1) + [1]) + pack([*offsets, 0]) + pack(ids)
    cmap = struct.pack('>HHHHI', 0, 1, 3, 1, 12) + struct.pack('>HHH', 4, len(body) + 6, 0) + body
    if every != ranges:
        cmap = wide(every)
    tables = {
        b'OS/2': struct.pack('>HhHHH', 4, 800, 400, 5, 0) + bytes(32) + struct.pack('>4I', 1, 0, 0, 0) + b'NONE'
        + struct.pack('>HHH', 0x40, 32, 0xf09b) + struct.pack('>hhhHH', 900, -300, 0, 900, 300)
        + struct.pack('>II', 1, 0) + struct.pack('>hhHHH', 500, 700, 0, 32, 1),
        b'cmap': cmap,
        b'glyf': glyph * 2,
        b'hhea': struct.pack('>IhhhHhhhhhh', 0x10000, 900, -300, 0, advance, 50, 50, 750, 1, 0, 0) + bytes(8)
        + struct.pack('>hH', 0, 3),
        b'hmtx': struct.pack('>HhHhHh', 800, 50, 300, 0, advance, 50),
        b'loca': struct.pack('>4I', 0, len(glyph), len(glyph), 2 * len(glyph)),
        **more,
    }
    return packed(name, tables, names)


if __name__ == '__main__':
    for name, of in FONTS.items():
        pathlib.Path(__file__).with_name(name + '.ttf').write_bytes(font('Loaded' + name, *of))
