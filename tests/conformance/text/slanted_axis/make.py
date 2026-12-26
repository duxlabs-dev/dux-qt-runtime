"""Writes the fonts of slanted_axis.qml: letters that an axis would lean, and make wider by half. `Named` has an instance
that leans, `Plain` has none."""
import pathlib
import struct
import sys

sys.path.insert(0, str(pathlib.Path(__file__).parent.parent / 'loaded_icons'))
from make import LATIN, font

fixed = lambda *v: struct.pack(f'>{len(v)}i', *(int(x * 65536) for x in v))


def tables(instances):
    fvar = struct.pack('>8H', 1, 0, 16, 2, 1, 20, len(instances), 8) + b'slnt' + fixed(-10, 0, 0) + struct.pack('>HH', 0, 256)
    fvar += b''.join(struct.pack('>HH', n, 0) + fixed(at) for n, at in instances)
    store = struct.pack('>HIHI', 1, 12, 1, 22) + struct.pack('>HHhhh', 1, 1, -0x4000, -0x4000, 0)
    store += struct.pack('>HHHHhhh', 3, 1, 1, 0, 0, 150, 300)
    return {b'fvar': fvar, b'HVAR': struct.pack('>HHIIII', 1, 0, 20, 0, 0, 0) + store,
            b'gvar': struct.pack('>HHHHIHHI', 1, 0, 1, 0, 28, 3, 0, 28) + bytes(8)}


for name, instances in dict(Plain=[], Named=[(257, 0), (258, -10)]).items():
    names = [(256, 'Slant'), (257, 'Regular'), (258, 'Slanted')]
    data = font('Slanted' + name, 600, LATIN, tables(instances), names)
    pathlib.Path(__file__).with_name(name + '.ttf').write_bytes(data)
