#!/usr/bin/env python3
"""Renders the application icon as a PNG.

Deliberately dependency-free: no image library, no design tool, so the icon can
be regenerated on any machine that has Python 3. The mark is a wireframe cube in
isometric projection, which is what the program makes.
"""

import math
import struct
import sys
import zlib

SIZE = 1024

BACKGROUND_TOP = (26, 30, 38)
BACKGROUND_BOTTOM = (46, 54, 68)
LINE_COLOR = (238, 242, 248)


def hexagon_vertices(radius, centre):
    """Six vertices of a pointy-top hexagon, which reads as a cube outline."""
    return [
        (
            centre + radius * math.cos(math.radians(angle)),
            centre + radius * math.sin(math.radians(angle)),
        )
        for angle in (270, 330, 30, 90, 150, 210)
    ]


def distance_to_segment(px, py, ax, ay, bx, by):
    dx, dy = bx - ax, by - ay
    length_squared = dx * dx + dy * dy
    if length_squared == 0:
        return math.hypot(px - ax, py - ay)
    t = max(0.0, min(1.0, ((px - ax) * dx + (py - ay) * dy) / length_squared))
    return math.hypot(px - (ax + t * dx), py - (ay + t * dy))


def render():
    centre = SIZE / 2
    radius = SIZE * 0.34
    vertices = hexagon_vertices(radius, centre)

    # Outer hexagon plus the three spokes that meet in the middle.
    segments = [(vertices[i], vertices[(i + 1) % 6]) for i in range(6)]
    for index in (0, 2, 4):
        segments.append((vertices[index], (centre, centre)))

    half_width = SIZE * 0.012
    rows = []
    for y in range(SIZE):
        row = bytearray()
        row.append(0)  # PNG filter type: none
        blend = y / (SIZE - 1)
        background = tuple(
            int(BACKGROUND_TOP[channel]
                + (BACKGROUND_BOTTOM[channel] - BACKGROUND_TOP[channel]) * blend)
            for channel in range(3)
        )
        for x in range(SIZE):
            distance = min(
                distance_to_segment(x, y, a[0], a[1], b[0], b[1]) for a, b in segments
            )
            if distance <= half_width:
                coverage = 1.0
            elif distance <= half_width + 2.0:
                coverage = (half_width + 2.0 - distance) / 2.0
            else:
                coverage = 0.0
            row.extend(
                int(background[channel] + (LINE_COLOR[channel] - background[channel]) * coverage)
                for channel in range(3)
            )
        rows.append(bytes(row))
    return b"".join(rows)


def chunk(tag, payload):
    return (
        struct.pack(">I", len(payload))
        + tag
        + payload
        + struct.pack(">I", zlib.crc32(tag + payload) & 0xFFFFFFFF)
    )


def write_png(path, raw):
    header = struct.pack(">IIBBBBB", SIZE, SIZE, 8, 2, 0, 0, 0)
    body = (
        b"\x89PNG\r\n\x1a\n"
        + chunk(b"IHDR", header)
        + chunk(b"IDAT", zlib.compress(raw, 9))
        + chunk(b"IEND", b"")
    )
    with open(path, "wb") as handle:
        handle.write(body)


if __name__ == "__main__":
    target = sys.argv[1] if len(sys.argv) > 1 else "icon.png"
    write_png(target, render())
    print(f"{target} ({SIZE}x{SIZE})")
