#!/usr/bin/env bash
# SPDX-License-Identifier: AGPL-3.0-or-later
#
# Makes the BMP corpus, crates/hyscribe-image/tests/corpus-bmp, with
# ImageMagick (`convert`) and Python 3 for the layouts it does not write: a
# top-down file, OS/2's 12 byte header, 16 bits a pixel, and 32 bits with no
# alpha mask. The files are committed: run it only to change the corpus, then
# record the golden again (bmp-golden.sh).
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/../.." && pwd)"
OUT="$ROOT/crates/hyscribe-image/tests/corpus-bmp"
TMP="$(mktemp -d /dev/shm/hyscribe-bmp.XXXXXX)"
trap 'rm -rf "$TMP"' EXIT
rm -rf "$OUT"
mkdir -p "$OUT"
cd "$TMP"
SRC="$ROOT/crates/hyscribe-image/tests/corpus"
convert "$SRC/photo.jpg" -resize 180x170! base.png
convert "$SRC/photo.jpg" -resize 181x171! odd.png
convert "$SRC/rgba.png" -resize 180x170! alpha.png
convert base.png "BMP3:$OUT/v3-24.bmp"
convert odd.png "BMP3:$OUT/v3-odd.bmp"
convert base.png "BMP:$OUT/v5-24.bmp"
convert base.png -colors 200 -compress None "BMP3:$OUT/pal8.bmp"
convert base.png -colors 16 "BMP3:$OUT/pal4.bmp"
convert odd.png -colors 16 "BMP3:$OUT/pal4-odd.bmp"
convert base.png -monochrome "BMP3:$OUT/pal1.bmp"
convert alpha.png "BMP:$OUT/alpha32.bmp"
convert base.png -colors 256 -compress RLE "BMP3:$OUT/rle8.bmp"
convert base.png -colorspace Gray -type TrueColor "BMP3:$OUT/gray24.bmp"
convert base.png -colorspace Gray -colors 256 -compress None "BMP3:$OUT/gray8.bmp"
convert alpha.png -colorspace Gray -type TrueColorAlpha "BMP:$OUT/gray-alpha32.bmp"
python3 -I - "$OUT" <<'PY'
import struct, sys
out = sys.argv[1]
w, h = 161, 152

def pixel(x, y):
    return ((x * 7) & 255, (y * 9) & 255, ((x + y) * 5) & 255)

def file(name, header, palette, rows, bits):
    stride = (w * bits + 31) // 32 * 4
    data = b''.join(row.ljust(stride, b'\0') for row in rows)
    offset = 14 + len(header) + len(palette)
    body = b'BM' + struct.pack('<IHHI', offset + len(data), 0, 0, offset) + header + palette + data
    open(f'{out}/{name}', 'wb').write(body)

def info(height, bits, compression=0, size=40, masks=b''):
    base = struct.pack('<IiiHHIIiiII', size, w, height, 1, bits, compression, 0, 2835, 2835, 0, 0)
    return base + masks

rows24 = [b''.join(bytes(pixel(x, y)[::-1]) for x in range(w)) for y in range(h)]
file('topdown.bmp', info(-h, 24), b'', rows24, 24)
file('bottom-up.bmp', info(h, 24), b'', rows24[::-1], 24)
core = struct.pack('<IHHHH', 12, w, h, 1, 24)
file('os2.bmp', core, b'', rows24[::-1], 24)
def p555(x, y):
    r, g, b = pixel(x, y)
    return struct.pack('<H', (r >> 3) << 10 | (g >> 3) << 5 | b >> 3)
file('rgb555.bmp', info(h, 16), b'', [b''.join(p555(x, y) for x in range(w)) for y in range(h)][::-1], 16)
def p565(x, y):
    r, g, b = pixel(x, y)
    return struct.pack('<H', (r >> 3) << 11 | (g >> 2) << 5 | b >> 3)
masks565 = struct.pack('<III', 0xF800, 0x07E0, 0x001F)
file('rgb565.bmp', info(h, 16, 3, masks=masks565), b'', [b''.join(p565(x, y) for x in range(w)) for y in range(h)][::-1], 16)
def p32(x, y):
    r, g, b = pixel(x, y)
    return bytes((b, g, r, 0x7f))
file('rgb32.bmp', info(h, 32), b'', [b''.join(p32(x, y) for x in range(w)) for y in range(h)][::-1], 32)
def p32z(x, y):
    r, g, b = pixel(x, y)
    return bytes((b, g, r, 0))
file('rgb32-zero.bmp', info(h, 32), b'', [b''.join(p32z(x, y) for x in range(w)) for y in range(h)][::-1], 32)
# 4 bits a pixel, run length encoded: runs of two pixels, a nibble each.
def rle4(y):
    out, x = b'', 0
    while x < w:
        n = min(w - x, 2)
        a = pixel(x, y)[0] >> 4
        b = pixel(x + 1, y)[0] >> 4 if n > 1 else 0
        out += bytes((n, a << 4 | b))
        x += n
    return out + b'\x00\x00'
palette = b''.join(bytes((16 * i + 8, 255 - 16 * i, 32 * (i % 8), 0)) for i in range(16))
data = b''.join(rle4(y) for y in range(h - 1, -1, -1)) + b'\x00\x01'
head = info(h, 4, 2)
head = head[:32] + struct.pack('<II', 16, 16) + head[40:]
offset = 14 + len(head) + len(palette)
open(f'{out}/rle4.bmp', 'wb').write(b'BM' + struct.pack('<IHHI', offset + len(data), 0, 0, offset) + head + palette + data)
PY
ls -l "$OUT"
