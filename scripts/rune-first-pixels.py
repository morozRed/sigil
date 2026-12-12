"""Compare two release builds with rune/tooling. Native summon timing is a separate check."""
import argparse
import json
import os
from pathlib import Path
import statistics
import subprocess
import tempfile


def sample(binary, width, height):
    with tempfile.TemporaryDirectory(prefix="sigil-first-pixels-") as home:
        result = subprocess.run(
            [binary, "panel", "--script", "crates/sigil/scripts/lanes/capture.json",
             "--at", "mark:typed", "--size", f"{width}x{height}", "--scale", "2",
             "--first-pixels", "--snap", f"{home}/typed.png", "--tree", f"{home}/tree.json"],
            env={**os.environ, "SIGIL_HOME": home, "SIGIL_REDUCE_MOTION": "0"},
            text=True, capture_output=True, timeout=15, check=True,
        )
        tree = json.loads(Path(home, "tree.json").read_text())
        field = next(e for e in tree["elements"] if e.get("key") == "field")
        if field["text"] != "want to benchmark virtual_rows tomorrow":
            raise ValueError("the typed capture did not arrive")
        lines = (result.stdout + result.stderr).splitlines()
        marker = next(line for line in lines if line.startswith("rune-first-pixels "))
        stats = json.loads(marker.split(" ", 1)[1])
        if stats["pixel_bytes"] != width * height * 16:
            raise ValueError("unexpected pixel buffer size")
        # Rune moved runtime construction across this boundary between the two pins.
        if "runtime_ms" in stats and "state_ms" in stats:
            stats["setup_ms"] = stats["state_ms"] + stats["runtime_ms"]
        stats["gpu_and_frame_ms"] = stats["gpu_init_ms"] + stats["frame_cpu_ms"]
        return stats


def compare(before, after, height, pairs):
    rows = ([], [])
    for i in range(pairs):
        for side in (i % 2, 1 - i % 2):
            rows[side].append(sample((before, after)[side], 720, height))
    print(f"720x{height} @2x, {pairs} alternating pairs, medians in ms")
    for key in ("setup_ms", "gpu_and_frame_ms", "readback_ms", "headless_ms"):
        if not all(key in group[0] for group in rows):
            continue
        a, b = [statistics.median(r[key] for r in group) for group in rows]
        print(f"{key:18} {a:7.2f} {b:7.2f} {b-a:+7.2f}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("before", type=Path)
    parser.add_argument("after", type=Path)
    args = parser.parse_args()
    for path in (args.before, args.after):
        print(subprocess.check_output([path, "--version"], text=True).strip())
        sample(path, 720, 500)
    compare(args.before, args.before, 500, 12)
    for size in (500, 1000):
        compare(args.before, args.after, size, 30)
