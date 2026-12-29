#!/usr/bin/env python3
"""Renders the application icon as a PNG.

Deliberately dependency-free: no image library, no design tool, so the icon can
be regenerated on any machine that has Python 3. The mark is a cube with a top
hat and a moustache: Mr.3D.

Usage: make_icon.py [target.png]

crates/gb-app/assets/icon.png is the same picture at 256 pixels, for the window
and the taskbar on Windows and Linux; renew it after changing anything here.
"""

import math
import struct
import sys
import zlib

SIZE = 1024
# Horizontal lines per pixel row; along a line the coverage is exact.
SUBLINES = 4

COS30 = math.sqrt(3) / 2

PAPER_TOP = (250, 252, 255)
PAPER_BOTTOM = (196, 214, 240)
CUBE_TOP = (150, 196, 255)
CUBE_LEFT = (74, 140, 240)
CUBE_RIGHT = (38, 92, 190)
INK = (24, 32, 52)
INK_LIGHT = (62, 76, 108)
BAND = (242, 158, 46)

# The nearest corner of the cube and the length of its edges.
CORNER = (512.0, 600.0)
EDGE = 262.0


# --- outlines ---------------------------------------------------------------


def squircle(centre, half, steps=720):
    """The rounded square macOS uses for icons."""
    points = []
    for index in range(steps):
        angle = 2 * math.pi * index / steps
        c, s = math.cos(angle), math.sin(angle)
        points.append(
            (
                centre[0] + half * math.copysign(abs(c) ** 0.4, c),
                centre[1] + half * math.copysign(abs(s) ** 0.4, s),
            )
        )
    return points


def arc(centre, rx, ry, start, end, steps=90):
    return [
        (
            centre[0] + rx * math.cos(math.radians(start + (end - start) * i / steps)),
            centre[1] + ry * math.sin(math.radians(start + (end - start) * i / steps)),
        )
        for i in range(steps + 1)
    ]


def ellipse(centre, rx, ry):
    return arc(centre, rx, ry, 0, 360)


def bezier(a, b, c, d, steps=40):
    points = []
    for index in range(steps + 1):
        t = index / steps
        u = 1 - t
        points.append(
            tuple(
                u**3 * a[k] + 3 * u * u * t * b[k] + 3 * u * t * t * c[k] + t**3 * d[k]
                for k in (0, 1)
            )
        )
    return points


def on_side(points, side):
    """Lays flat points (away from the front edge, down) onto a cube side."""
    return [
        (CORNER[0] + side * u * COS30, CORNER[1] + v - u / 2) for u, v in points
    ]


def tube(centre_x, bottom, top, lower, upper, squash):
    """A standing, slightly flared tube seen from above, without its lid."""
    return arc((centre_x, bottom), lower, lower * squash, 0, 180) + arc(
        (centre_x, top), upper, upper * squash, 180, 0
    )


# --- painting ---------------------------------------------------------------


class Canvas:
    def __init__(self):
        # Premultiplied red, green, blue and alpha, 0 to 1.
        self.rows = [[0.0] * (SIZE * 4) for _ in range(SIZE)]

    def fill(self, outline, colour, opacity=1.0):
        """Fills a closed outline. `colour` is a colour or a function of y."""
        ys = [y for _, y in outline]
        first = max(0, math.floor(min(ys)))
        last = min(SIZE - 1, math.ceil(max(ys)))
        edges = [
            (a, b) if a[1] < b[1] else (b, a)
            for a, b in zip(outline, outline[1:] + outline[:1])
            if a[1] != b[1]
        ]
        for y in range(first, last + 1):
            near = [e for e in edges if e[0][1] < y + 1 and e[1][1] > y]
            cover = {}
            for line in range(SUBLINES):
                at = y + (line + 0.5) / SUBLINES
                cuts = sorted(
                    a[0] + (at - a[1]) * (b[0] - a[0]) / (b[1] - a[1])
                    for a, b in near
                    if a[1] <= at < b[1]
                )
                for left, right in zip(cuts[::2], cuts[1::2]):
                    left, right = max(0.0, left), min(float(SIZE), right)
                    for x in range(int(left), min(SIZE, math.ceil(right))):
                        part = min(right, x + 1) - max(left, x)
                        cover[x] = cover.get(x, 0.0) + part / SUBLINES
            tone = [c / 255 for c in (colour(y) if callable(colour) else colour)]
            row = self.rows[y]
            for x, part in cover.items():
                alpha = min(1.0, part) * opacity
                for k, value in enumerate((*tone, 1.0)):
                    at = x * 4 + k
                    row[at] = value * alpha + row[at] * (1 - alpha)

    def png(self):
        raw = bytearray()
        for row in self.rows:
            raw.append(0)  # PNG filter type: none
            for at in range(0, SIZE * 4, 4):
                alpha = row[at + 3]
                scale = 255 / alpha if alpha else 0.0
                raw.extend(min(255, round(row[at + k] * scale)) for k in range(3))
                raw.append(min(255, round(alpha * 255)))
        header = struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)
        return (
            b"\x89PNG\r\n\x1a\n"
            + chunk(b"IHDR", header)
            + chunk(b"IDAT", zlib.compress(bytes(raw), 9))
            + chunk(b"IEND", b"")
        )


def chunk(tag, payload):
    return (
        struct.pack(">I", len(payload))
        + tag
        + payload
        + struct.pack(">I", zlib.crc32(tag + payload) & 0xFFFFFFFF)
    )


def blend(top, bottom, start, end):
    def tone(y):
        t = min(1.0, max(0.0, (y - start) / (end - start)))
        return tuple(a + (b - a) * t for a, b in zip(top, bottom))

    return tone


def render():
    canvas = Canvas()
    x, y = CORNER
    wide, half = EDGE * COS30, EDGE / 2

    # Plate with a soft shadow, on Apple's 824-of-1024 grid.
    for step in range(12):
        canvas.fill(squircle((512, 524), 436 - step * 2), (0, 0, 0), 0.012)
    canvas.fill(squircle((512, 512), 412), blend(PAPER_TOP, PAPER_BOTTOM, 100, 924))

    # The cube and its shadow on the ground.
    for step in range(10):
        spread = 1.14 - step * 0.015
        canvas.fill(ellipse((x, y + half), wide * spread, 148 * spread), INK, 0.025)
    top = [(x, y), (x + wide, y - half), (x, y - EDGE), (x - wide, y - half)]
    left = [(x, y), (x - wide, y - half), (x - wide, y + half), (x, y + EDGE)]
    right = [(x, y), (x + wide, y - half), (x + wide, y + half), (x, y + EDGE)]
    canvas.fill(top, CUBE_TOP)
    canvas.fill(left, CUBE_LEFT)
    canvas.fill(right, CUBE_RIGHT)

    # The moustache bends around the front edge.
    whisker = (
        bezier((0, 70), (50, 38), (105, 66), (132, 108))
        + bezier((132, 108), (160, 140), (196, 128), (206, 84))
        + bezier((206, 84), (232, 150), (190, 196), (130, 186))
        + bezier((130, 186), (80, 178), (40, 160), (0, 118))
    )
    for side in (-1, 1):
        canvas.fill(on_side(whisker, side), INK)

    # The hat stands in the middle of the top side.
    squash = 1 / math.sqrt(3)
    ground = y - half
    canvas.fill(ellipse((x, ground + 10), 172, 172 * squash), INK, 0.25)
    canvas.fill(ellipse((x, ground), 164, 164 * squash), INK)
    canvas.fill(ellipse((x, ground - 9), 158, 158 * squash), INK_LIGHT)
    canvas.fill(tube(x, ground - 14, 268, 98, 112, squash), INK)
    canvas.fill(tube(x, ground - 14, ground - 58, 98, 101, squash), BAND)
    # The band hides behind the front of the crown above it.
    canvas.fill(tube(x, ground - 58, 268, 101, 112, squash), INK)
    canvas.fill(ellipse((x, 268), 112, 112 * squash), INK_LIGHT)
    return canvas.png()


if __name__ == "__main__":
    target = sys.argv[1] if len(sys.argv) > 1 else "icon.png"
    with open(target, "wb") as handle:
        handle.write(render())
    print(f"{target} ({SIZE}x{SIZE})")
