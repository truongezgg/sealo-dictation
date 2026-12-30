"""icons-b.png (GPT image, six tiles on green) -> ../icons.bin (six 48x48 RGBA) and ../icon.o (the exe's own icon, tile 2).
Needs Pillow. Run after changing the sheet, then build."""
import struct
from pathlib import Path

from PIL import Image, ImageChops, ImageDraw, ImageFilter

HERE = Path(__file__).parent
sheet = Image.open(HERE / 'icons-b.png').convert('RGB')
cw, ch = sheet.width // 3, sheet.height // 2
tiles = []
for i in range(6):
    cell = sheet.crop((i % 3 * cw, i // 3 * ch, (i % 3 + 1) * cw, (i // 3 + 1) * ch))
    # the green outside is what a flood from the corners reaches: green inside a picture stays
    marked = cell.copy()
    for corner in ((0, 0), (cw - 1, 0), (0, ch - 1), (cw - 1, ch - 1)):
        ImageDraw.floodfill(marked, corner, (255, 0, 255), thresh=150)
    r, g, b = ImageChops.difference(marked, Image.new('RGB', cell.size, (255, 0, 255))).split()
    mask = ImageChops.lighter(ImageChops.lighter(r, g), b).point(lambda v: 255 if v else 0).filter(ImageFilter.MinFilter(7))
    x0, y0, x1, y1 = mask.getbbox()
    side = max(x1 - x0, y1 - y0)
    cell.putalpha(mask)
    x, y = (x0 + x1 - side) // 2, (y0 + y1 - side) // 2
    tiles.append(cell.crop((x, y, x + side, y + side)))
    print(i, cell.size, (x0, y0, x1, y1))


def small(tile, size):
    return tile.convert('RGBa').resize((size, size), Image.LANCZOS).convert('RGBA')


(HERE.parent / 'icons.bin').write_bytes(b''.join(small(t, 48).tobytes() for t in tiles))


def dib(im):
    n = im.width
    px = im.transpose(Image.FLIP_TOP_BOTTOM).tobytes('raw', 'BGRA')
    return struct.pack('<IiiHHIIiiII', 40, n, n * 2, 1, 32, 0, len(px), 0, 0, 0, 0) + px + b'\0' * (((n + 31) // 32 * 4) * n)


# a COFF object with one .rsrc section, what windres would make: RT_ICON 1..n and RT_GROUP_ICON 1
sizes = [16, 24, 32, 48]
pictures = [dib(small(tiles[2], n)) for n in sizes]
group = struct.pack('<HHH', 0, 1, len(sizes)) + b''.join(struct.pack('<BBBBHHIH', n, n, 0, 0, 1, 32, len(p), i + 1) for i, (n, p) in enumerate(zip(sizes, pictures)))
leaves = [(3, i + 1, p) for i, p in enumerate(pictures)] + [(14, 1, group)]
kinds = sorted({k for k, _, _ in leaves})
directory = lambda n: struct.pack('<IIHHHH', 0, 0, 0, 0, 0, n)
size_dir = lambda n: 16 + 8 * n
at_kind, at_id = {}, {}
offset = size_dir(len(kinds))
for k in kinds:
    at_kind[k] = offset
    offset += size_dir(sum(l[0] == k for l in leaves))
for k, i, _ in leaves:
    at_id[k, i] = offset
    offset += size_dir(1)
entries = offset
data_at = entries + 16 * len(leaves)
tree = directory(len(kinds)) + b''.join(struct.pack('<II', k, at_kind[k] | 1 << 31) for k in kinds)
for k in kinds:
    ids = [i for q, i, _ in leaves if q == k]
    tree += directory(len(ids)) + b''.join(struct.pack('<II', i, at_id[k, i] | 1 << 31) for i in ids)
for n in range(len(leaves)):
    tree += directory(1) + struct.pack('<II', 1033, entries + 16 * n)
blob, relocations = b'', b''
for n, (_, _, p) in enumerate(leaves):
    tree += struct.pack('<IIII', data_at + len(blob), len(p), 0, 0)
    relocations += struct.pack('<IIH', entries + 16 * n, 0, 3)  # ADDR32NB against the section symbol
    blob += p + b'\0' * (-len(p) % 8)
section = tree + blob
raw = 20 + 40
symbols = raw + len(section) + len(relocations)
(HERE.parent / 'icon.o').write_bytes(
    struct.pack('<HHIIIHH', 0x8664, 1, 0, symbols, 1, 0, 0)
    + struct.pack('<8sIIIIIIHHI', b'.rsrc', 0, 0, len(section), raw, raw + len(section), 0, len(leaves), 0, 0x40000040)
    + section + relocations
    + struct.pack('<8sIhHBB', b'.rsrc', 0, 1, 0, 3, 0) + struct.pack('<I', 4))
print('icon.o', symbols, 'bytes')
