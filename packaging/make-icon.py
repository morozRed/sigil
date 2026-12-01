#!/usr/bin/env python3
"""Build icon.icns from the README's star using macOS sips and iconutil."""
from pathlib import Path
import subprocess
import tempfile

HERE = Path(__file__).resolve().parent
STAR = HERE.parent / "docs/assets/sigil-star.svg"


def main():
    mark = STAR.read_text().replace('width="48" height="48"', 'x="220" y="220" width="584" height="584"')
    plate = '<rect x="103" y="103" width="818" height="818" rx="182" fill="#1b1b1b" stroke="#3a3a3a" stroke-width="6"/>'
    with tempfile.TemporaryDirectory() as temp:
        root = Path(temp)
        artwork = root / "icon.svg"
        artwork.write_text(
            '<svg xmlns="http://www.w3.org/2000/svg" width="1024" height="1024" viewBox="0 0 1024 1024">'
            + plate + mark + "</svg>"
        )
        base = root / "icon.png"
        subprocess.run(
            ["sips", "-s", "format", "png", artwork, "--out", base],
            check=True, capture_output=True,
        )
        iconset = root / "icon.iconset"
        iconset.mkdir()
        for points in (16, 32, 128, 256, 512):
            for scale in (1, 2):
                suffix = "@2x" if scale == 2 else ""
                name = f"icon_{points}x{points}{suffix}.png"
                pixels = str(points * scale)
                subprocess.run(
                    ["sips", "-z", pixels, pixels, base, "--out", iconset / name],
                    check=True, capture_output=True,
                )
        subprocess.run(
            ["iconutil", "-c", "icns", iconset, "-o", HERE / "icon.icns"],
            check=True,
        )


if __name__ == "__main__":
    main()
