#!/usr/bin/env python3
"""Draws icon.icns: the plate's graphite square with a four-point orange star.
Run: packaging/make-icon.py (needs macOS sips and iconutil)."""
import os
import struct
import subprocess
import tempfile
import zlib

SIZE = 1024
SAMPLES = 3
PLATE = (0x1B, 0x1B, 0x1B)
EDGE = (0x3A, 0x3A, 0x3A)
ORANGE = (0xFF, 0x6A, 0x1F)
MARGIN = 100
CORNER = 185
STAR = 300


def square_distance(x, y):
    half = SIZE / 2 - MARGIN
    dx, dy = abs(x - SIZE / 2) - (half - CORNER), abs(y - SIZE / 2) - (half - CORNER)
    return (max(dx, 0) ** 2 + max(dy, 0) ** 2) ** 0.5 + min(max(dx, dy), 0) - CORNER


def in_star(x, y):
    u, v = abs(x - SIZE / 2) / STAR, abs(y - SIZE / 2) / STAR
    return u ** (2 / 3) + v ** (2 / 3) <= 1


def pixel(px, py):
    total = [0.0, 0.0, 0.0, 0.0]
    for sy in range(SAMPLES):
        for sx in range(SAMPLES):
            x, y = px + (sx + 0.5) / SAMPLES, py + (sy + 0.5) / SAMPLES
            d = square_distance(x, y)
            if d > 0:
                continue
            colour = ORANGE if in_star(x, y) else EDGE if d > -6 else PLATE
            for i in range(3):
                total[i] += colour[i]
            total[3] += 255
    n = SAMPLES * SAMPLES
    alpha = total[3] / n
    if alpha == 0:
        return bytes(4)
    covered = total[3] / 255
    return bytes([round(total[i] / covered) for i in range(3)] + [round(alpha)])


def png(path):
    rows = []
    for py in range(SIZE):
        rows.append(b"\x00" + b"".join(pixel(px, py) for px in range(SIZE)))
    raw = zlib.compress(b"".join(rows), 9)

    def chunk(kind, data):
        body = kind + data
        return struct.pack(">I", len(data)) + body + struct.pack(">I", zlib.crc32(body))

    with open(path, "wb") as file:
        file.write(b"\x89PNG\r\n\x1a\n")
        file.write(chunk(b"IHDR", struct.pack(">IIBBBBB", SIZE, SIZE, 8, 6, 0, 0, 0)))
        file.write(chunk(b"IDAT", raw))
        file.write(chunk(b"IEND", b""))


def main():
    here = os.path.dirname(os.path.abspath(__file__))
    with tempfile.TemporaryDirectory() as tmp:
        base = os.path.join(tmp, "base.png")
        png(base)
        iconset = os.path.join(tmp, "icon.iconset")
        os.mkdir(iconset)
        for points in (16, 32, 128, 256, 512):
            for scale in (1, 2):
                name = f"icon_{points}x{points}{'@2x' if scale == 2 else ''}.png"
                px = points * scale
                subprocess.run(["sips", "-z", str(px), str(px), base, "--out", os.path.join(iconset, name)],
                               check=True, capture_output=True)
        subprocess.run(["iconutil", "-c", "icns", iconset, "-o", os.path.join(here, "icon.icns")], check=True)


main()
