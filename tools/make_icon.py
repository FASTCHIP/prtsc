"""Draw prtsc's capture frame and pointer. Requires Pillow only to regenerate artwork."""

import io
import math
import struct
from pathlib import Path

from PIL import Image, ImageDraw

ASSETS = Path(__file__).resolve().parents[1] / "assets"
SIZES = (16, 20, 24, 32, 40, 48, 64, 96, 128, 256)


def draw_icon(size):
    # Render each grid independently. Small icons need a bolder white frame.
    n = max(512, size * 6)
    k = n / 256
    small = size <= 24

    def px(v):
        return round(v * k)

    def box(*coords):
        return tuple(px(t) for t in coords)

    gradient = Image.new("RGB", (256, 256))
    stops = [(0.0, (25, 197, 223)), (0.32, (8, 131, 242)),
             (0.66, (42, 71, 209)), (1.0, (39, 20, 120))]

    def color(t):
        for (lo, a), (hi, b) in zip(stops, stops[1:]):
            if t <= hi:
                return tuple(round(x + (y - x) * ((t - lo) / (hi - lo)))
                             for x, y in zip(a, b))
        return stops[-1][1]

    gradient.putdata([color((0.42*x + 0.58*y) / 255)
                      for y in range(256) for x in range(256)])
    img = gradient.resize((n, n), Image.Resampling.BICUBIC).convert("RGBA")
    mask = Image.new("L", img.size)
    ImageDraw.Draw(mask).rounded_rectangle(box(4, 4, 252, 252), px(57), fill=255)
    img.putalpha(mask)
    ctx = ImageDraw.Draw(img)
    if not small:
        ctx.rounded_rectangle(box(5, 5, 251, 251), px(56), outline="#3986ed", width=px(1.5))

    # Three rounded viewfinder corners. The open corner is occupied by the pointer.
    x, y, reach = (48, 48, 100) if small else (52, 52, 104)
    r = 16 if small else 12
    for mirror_x, mirror_y in [(False, False), (True, False), (False, True)]:
        path = [(reach, y)]
        for j in range(21):
            angle = math.pi * j / 40
            path.append((x + 23 - 23 * math.sin(angle), y + 23 - 23 * math.cos(angle)))
        path.append((x, reach))
        coords = [(256-a if mirror_x else a, 256-b if mirror_y else b) for a, b in path]
        for offset, ink in ([(0, "white")] if small else [(3, "#1666c7"), (0, "white")]):
            points = [box(a, b+offset) for a, b in coords]
            ctx.line(points, fill=ink, width=px(2*r), joint="curve")
            for a, b in (coords[0], coords[-1]):
                ctx.ellipse(box(a-r, b-r+offset, a+r, b+r+offset), fill=ink)

    # Asymmetric mouse arrow, deliberately not a crosshair or camera shutter.
    points = [(101, 100), (222, 146), (176, 160), (213, 197), (196, 214),
              (158, 176), (145, 221)] if small else [
        (104, 103), (222, 145), (174, 159), (215, 200), (198, 217),
        (157, 176), (144, 221)]
    if not small:
        ctx.polygon([box(a, b+5) for a, b in points], fill="#192ea0")
    ctx.polygon([box(a, b) for a, b in points], fill="#ffdf62" if small else "#ffce38")
    if not small:
        ctx.polygon([box(*points[i]) for i in (0, 1, 2)], fill="#ffed93")
        ctx.polygon([box(*points[i]) for i in (0, 5, 6)], fill="#ffb525")
    return img.resize((size, size), Image.Resampling.LANCZOS)


def main():
    frames = []
    for size in SIZES:
        buffer = io.BytesIO()
        draw_icon(size).save(buffer, format="PNG", optimize=True)
        frames.append(buffer.getvalue())
    ASSETS.mkdir(exist_ok=True)
    (ASSETS / "app_icon.png").write_bytes(frames[-1])
    offset = 6 + len(SIZES) * 16
    header = bytearray(struct.pack("<HHH", 0, 1, len(frames)))
    for size, data in zip(SIZES, frames):
        edge = size % 256
        header.extend(struct.pack("<BBBBHHII", edge, edge, 0, 0, 1, 32, len(data), offset))
        offset += len(data)
    (ASSETS / "app_icon.ico").write_bytes(header + b"".join(frames))


if __name__ == "__main__":
    main()
