"""Writes the small fonts of line_metrics.qml: one square for a letter, and line heights that disagree between tables.

Dots is for ellipsis_of_the_font.qml: the only one with a full stop, a narrow one."""
import pathlib
import struct
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent.parent / 'loaded_icons'))
from make import packed

# Of each: hhea, typographic (ascent, descent, gap), Windows (ascent, descent), whether the typographic one is to be used.
FONTS = dict(
    Windows=((900, -300, 50), (800, -200, 200), (1000, 200), 0),
    Typographic=((900, -300, 50), (800, -200, 200), (1000, 200), 1),
    NoWindows=((900, -300, 50), (800, -200, 200), (0, 0), 0),
    NoTypographic=((900, -300, 50), (0, 0, 0), (1000, 200), 1),
    OnlyTypographic=((0, 0, 0), (800, -200, 200), (0, 0), 0),
    Dots=((900, -300, 0), (900, -300, 0), (900, 300), 0),
)


def square(size):
    p = struct.pack('>hhhhh', 1, 50, 0, 50 + size, size) + struct.pack('>HH', 3, 0) + bytes([1] * 4)
    return p + struct.pack('>hhhh', 50, 0, size, 0) + struct.pack('>hhhh', 0, size, 0, -size)


def font(name, hhea, typo, windows, use):
    glyphs = [square(700), b'', square(700)]
    loca, at = [0], 0
    for g in glyphs:
        at += len(g)
        loca.append(at)
    # Space, and all from A to Z as the square.
    segments = [(32, 32, 1), *[(46, 46, 1)] * (name == 'LineDots'), (65, 90, None), (0xffff, 0xffff, 0)]
    n = len(segments)
    ends = b''.join(struct.pack('>H', e) for _, e, _ in segments)
    starts = b''.join(struct.pack('>H', s) for s, _, _ in segments)
    delta = b''.join(struct.pack('>H', {None: 0, 0: 1}.get(g, (1 - s) & 0xffff)) for s, _, g in segments)
    offsets = b''.join(struct.pack('>H', 4 if g is None else 0) for _, _, g in segments)
    ids = struct.pack('>26H', *[2] * 26)
    body = struct.pack('>HHHH', n * 2, 4, 1, 2) + ends + b'\0\0' + starts + delta + offsets + ids
    cmap = struct.pack('>HHHHI', 0, 1, 3, 1, 12) + struct.pack('>HHH', 4, len(body) + 6, 0) + body
    tables = {
        b'OS/2': struct.pack('>HhHHH', 4, 800, 400, 5, 0) + struct.pack('>10h', *[0] * 10) + struct.pack('>h', 0) + bytes(10)
        + struct.pack('>4I', 1, 0, 0, 0) + b'NONE' + struct.pack('>HHH', 0x40 | use << 7, 32, 90)
        + struct.pack('>hhhHH', *typo, *windows) + struct.pack('>II', 1, 0) + struct.pack('>hhHHH', 500, 700, 0, 32, 1),
        b'cmap': cmap,
        b'glyf': b''.join(glyphs),
        b'hhea': struct.pack('>IhhhHhhhhhh', 0x10000, *hhea, 800, 50, 50, 750, 1, 0, 0) + bytes(8) + struct.pack('>hH', 0, 3),
        b'hmtx': struct.pack('>HhHhHh', 800, 50, 300, 0, 800, 50),
        b'loca': struct.pack('>4I', *loca),
    }
    return packed(name, tables)


for name, of in FONTS.items():
    open(__file__.rsplit('/', 1)[0] + f'/{name}.ttf', 'wb').write(font('Line' + name, *of))
