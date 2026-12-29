"""Generate the 160x128 Tactical Amber & Black HXZ Firmware boot logo."""
import math
import os
import struct
import zlib

W, H = 160, 128

# Pure-Python 160x128 RGB framebuffer (zero external deps, crisp pixel art)
fb = [[(0, 0, 0) for _ in range(W)] for _ in range(H)]

AMBER = (255, 184, 0)
AMBER_HI = (255, 224, 96)
AMBER_DIM = (110, 74, 0)
AMBER_GRID = (28, 20, 4)
CHARCOAL = (24, 26, 28)
WHITE = (235, 235, 235)
GRAY = (130, 134, 140)


def px(x, y, c):
    if 0 <= x < W and 0 <= y < H:
        fb[y][x] = c


def rect(x, y, w, h, c):
    for j in range(y, y + h):
        for i in range(x, x + w):
            px(i, j, c)


def hline(x, y, w, c):
    rect(x, y, w, 1, c)


def vline(x, y, h, c):
    rect(x, y, 1, h, c)


# 1. Subtle tactical reticle grid
for x in range(16, W, 16):
    for y in range(12, H - 12, 4):
        px(x, y, AMBER_GRID)
for y in range(16, H - 12, 16):
    for x in range(12, W - 12, 4):
        px(x, y, AMBER_GRID)

# 2. Corner HUD brackets
for (cx, cy, dx, dy) in [(6, 6, 1, 1), (W - 7, 6, -1, 1), (6, H - 7, 1, -1), (W - 7, H - 7, -1, -1)]:
    for k in range(14):
        px(cx + dx * k, cy, AMBER_DIM)
        px(cx, cy + dy * k, AMBER_DIM)
    for k in range(2):
        px(cx + dx * k, cy + dy, AMBER)
        px(cx + dx, cy + dy * k, AMBER)

# Top subtle status line
hline(24, 8, W - 48, AMBER_GRID)

# 3. Bold geometric "H X Z" emblem (each glyph 34x40, centered)
# Total width: 34 + 10 + 34 + 10 + 34 = 122 -> start x = (160 - 122)//2 = 19, y = 20
Y0 = 20
GH = 40
ST = 7  # stroke thickness

# Letter H (x = 19..53)
hx = 19
rect(hx, Y0, ST, GH, AMBER)
rect(hx + 34 - ST, Y0, ST, GH, AMBER)
rect(hx, Y0 + 16, 34, ST, AMBER)
# Subtle top bevel highlight
hline(hx, Y0, ST, AMBER_HI)
hline(hx + 34 - ST, Y0, ST, AMBER_HI)
hline(hx + ST, Y0 + 16, 34 - 2 * ST, AMBER_HI)

# Letter X (x = 63..97)
xx = 63
for dy in range(GH):
    t = dy / (GH - 1)
    c1 = int(round(xx + t * (34 - ST)))
    c2 = int(round(xx + (1.0 - t) * (34 - ST)))
    rect(c1, Y0 + dy, ST, 1, AMBER)
    rect(c2, Y0 + dy, ST, 1, AMBER)
hline(xx, Y0, ST, AMBER_HI)
hline(xx + 34 - ST, Y0, ST, AMBER_HI)

# Letter Z (x = 107..141)
zx = 107
rect(zx, Y0, 34, ST, AMBER)
rect(zx, Y0 + GH - ST, 34, ST, AMBER)
for dy in range(ST, GH - ST):
    t = (dy - ST) / max(1, (GH - 2 * ST - 1))
    cx = int(round(zx + (1.0 - t) * (34 - ST)))
    rect(cx, Y0 + dy, ST, 1, AMBER)
hline(zx, Y0, 34, AMBER_HI)

# 4. Modulated RF carrier wave below the emblem (y = 70..88)
WY = 79
hline(16, WY, W - 32, CHARCOAL)
for i in range(16, W - 16):
    u = (i - 16) / (W - 32)
    env = math.sin(u * math.pi) ** 1.3
    y1 = int(round(WY - env * 9.0 * math.sin(u * 10.0 * math.pi)))
    y2 = int(round(WY - env * 9.0 * math.sin(((i + 1 - 16) / (W - 32)) * 10.0 * math.pi)))
    lo, hi = min(y1, y2), max(y1, y2)
    for yy in range(lo, hi + 1):
        px(i, yy, AMBER_HI if abs(yy - WY) > 5 else AMBER)

# 5. Crisp 5x7 bitmap font for subtitle
FONT = {
    'A': ["01110", "10001", "10001", "11111", "10001", "10001", "10001"],
    'B': ["11110", "10001", "10001", "11110", "10001", "10001", "11110"],
    'C': ["01110", "10001", "10000", "10000", "10000", "10001", "01110"],
    'E': ["11111", "10000", "10000", "11110", "10000", "10000", "11111"],
    'F': ["11111", "10000", "10000", "11110", "10000", "10000", "10000"],
    'H': ["10001", "10001", "10001", "11111", "10001", "10001", "10001"],
    'I': ["01110", "00100", "00100", "00100", "00100", "00100", "01110"],
    'K': ["10001", "10010", "10100", "11000", "10100", "10010", "10001"],
    'M': ["10001", "11011", "10101", "10101", "10001", "10001", "10001"],
    'P': ["11110", "10001", "10001", "11110", "10000", "10000", "10000"],
    'R': ["11110", "10001", "10001", "11110", "10100", "10010", "10001"],
    'S': ["01111", "10000", "10000", "01110", "00001", "00001", "11110"],
    'T': ["11111", "00100", "00100", "00100", "00100", "00100", "00100"],
    'U': ["10001", "10001", "10001", "10001", "10001", "10001", "01110"],
    'V': ["10001", "10001", "10001", "10001", "10001", "01010", "00100"],
    'W': ["10001", "10001", "10001", "10101", "10101", "11011", "10001"],
    'X': ["10001", "10001", "01010", "00100", "01010", "10001", "10001"],
    'Z': ["11111", "00001", "00010", "00100", "01000", "10000", "11111"],
    '0': ["01110", "10011", "10101", "10101", "11001", "10001", "01110"],
    '1': ["00100", "01100", "00100", "00100", "00100", "00100", "01110"],
    '2': ["01110", "10001", "00001", "00110", "01000", "10000", "11111"],
    '4': ["00010", "00110", "01010", "10010", "11111", "00010", "00010"],
    '5': ["11111", "10000", "11110", "00001", "00001", "10001", "01110"],
    '8': ["01110", "10001", "10001", "01110", "10001", "10001", "01110"],
    '9': ["01110", "10001", "10001", "01111", "00001", "10001", "01110"],
    '-': ["00000", "00000", "00000", "11111", "00000", "00000", "00000"],
    '/': ["00001", "00010", "00010", "00100", "01000", "01000", "10000"],
    '.': ["00000", "00000", "00000", "00000", "00000", "01100", "01100"],
    ' ': ["00000"] * 7,
}


def draw_text_centered(text, y, color, spacing=1):
    w = len(text) * (5 + spacing) - spacing
    x = (W - w) // 2
    for ch in text:
        g = FONT.get(ch, FONT[' '])
        for ry, row in enumerate(g):
            for rx, bit in enumerate(row):
                if bit == '1':
                    px(x + rx, y + ry, color)
        x += 5 + spacing


draw_text_centered("HXZ FIRMWARE", 95, WHITE, spacing=2)
draw_text_centered("UV-5RM  BK4819/4829", 109, GRAY, spacing=1)

# Write raw little-endian RGB565
out_dir = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..")
raw = bytearray()
for y in range(H):
    for x in range(W):
        r, g, b = fb[y][x]
        raw += struct.pack("<H", ((r >> 3) << 11) | ((g >> 2) << 5) | (b >> 3))
assert len(raw) == W * H * 2
rgb_path = os.path.join(out_dir, "hxz_logo.rgb565")
open(rgb_path, "wb").write(raw)


# Write 4x scaled PNG preview (pure Python zlib PNG encoder)
def write_png(path, pixels, scale=4):
    pw, ph = W * scale, H * scale
    raw_rows = bytearray()
    for y in range(H):
        row = bytearray([0])
        for x in range(W):
            r, g, b = pixels[y][x]
            row.extend([r, g, b] * scale)
        for _ in range(scale):
            raw_rows.extend(row)

    def chunk(tag, data):
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", zlib.crc32(tag + data) & 0xFFFFFFFF)

    ihdr = struct.pack(">IIBBBBB", pw, ph, 8, 2, 0, 0, 0)
    png = b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", ihdr) + chunk(b"IDAT", zlib.compress(bytes(raw_rows), 6)) + chunk(b"IEND", b"")
    open(path, "wb").write(png)


png_path = os.path.join(out_dir, "hxz_logo_preview.png")
write_png(png_path, fb, scale=4)
print(f"Wrote {rgb_path} ({len(raw)} bytes) and {png_path}")
