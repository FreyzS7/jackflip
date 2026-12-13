"""Draws res/jackflip.ico (16-256 px): a 3.5 mm plug with a flip arc on a dark tile.

Run: python res/make_icon.py   (needs: pip install cairocffi pillow)
"""

import io
import math
import pathlib

import cairocffi as cairo
from PIL import Image

TILE = (0x17 / 255, 0x1A / 255, 0x20 / 255)
PLUG = (0xF2 / 255, 0xF4 / 255, 0xF7 / 255)
ACCENT = (0x3D / 255, 0xDC / 255, 0x97 / 255)


def rounded(ctx, x, y, w, h, r):
    ctx.new_sub_path()
    ctx.arc(x + w - r, y + r, r, -math.pi / 2, 0)
    ctx.arc(x + w - r, y + h - r, r, 0, math.pi / 2)
    ctx.arc(x + r, y + h - r, r, math.pi / 2, math.pi)
    ctx.arc(x + r, y + r, r, math.pi, 3 * math.pi / 2)
    ctx.close_path()


def draw(size):
    surf = cairo.ImageSurface(cairo.FORMAT_ARGB32, size, size)
    ctx = cairo.Context(surf)
    s = size / 64.0
    ctx.scale(s, s)

    rounded(ctx, 2, 2, 60, 60, 14)
    ctx.set_source_rgb(*TILE)
    ctx.fill()

    # Plug, drawn upright then tilted.
    ctx.save()
    ctx.translate(27, 35)
    ctx.rotate(math.radians(-35))
    ctx.set_source_rgb(*PLUG)
    rounded(ctx, -5.5, 2, 11, 18, 3)  # body
    ctx.fill()
    ctx.rectangle(-3, -16, 6, 18)  # sleeve
    ctx.fill()
    ctx.set_source_rgb(*TILE)
    ctx.rectangle(-3.2, -9, 6.4, 1.8)  # ring gaps
    ctx.rectangle(-3.2, -14, 6.4, 1.6)
    ctx.fill()
    ctx.set_source_rgb(*PLUG)
    ctx.arc(0, -17, 3, math.pi, 2 * math.pi)  # tip
    ctx.fill()
    ctx.restore()

    # Flip arc with arrowhead.
    ctx.set_source_rgb(*ACCENT)
    ctx.set_line_width(5 if size <= 24 else 4.2)
    ctx.set_line_cap(cairo.LINE_CAP_ROUND)
    cx, cy, r = 30, 32, 20
    a0, a1 = math.radians(-70), math.radians(28)
    ctx.arc(cx, cy, r, a0, a1)
    ctx.stroke()
    ex, ey = cx + r * math.cos(a1), cy + r * math.sin(a1)
    tang = a1 + math.pi / 2
    head = 7.5
    ctx.move_to(ex + head * math.cos(tang), ey + head * math.sin(tang))
    ctx.line_to(ex + head * 0.9 * math.cos(tang - 2.3), ey + head * 0.9 * math.sin(tang - 2.3))
    ctx.line_to(ex + head * 0.9 * math.cos(tang + 2.3), ey + head * 0.9 * math.sin(tang + 2.3))
    ctx.close_path()
    ctx.fill()

    buf = io.BytesIO()
    surf.write_to_png(buf)
    return Image.open(io.BytesIO(buf.getvalue())).convert("RGBA")


def main():
    here = pathlib.Path(__file__).parent
    sizes = [16, 20, 24, 32, 40, 48, 64, 256]
    images = [draw(n) for n in sizes]
    images[-1].save(here / "jackflip.ico", sizes=[(n, n) for n in sizes], append_images=images[:-1])
    sheet = Image.new("RGBA", (sum(sizes) + 10 * len(sizes), 256), (40, 40, 40, 255))
    x = 0
    for im in images:
        sheet.alpha_composite(im, (x, 0))
        x += im.width + 10
    sheet.save("/tmp/jackflip_icon_sheet.png")


if __name__ == "__main__":
    main()
