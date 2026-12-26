"""Check the player's own rendered frames, including the hidden focus-neutral fixture.

Input is a directory (or directories) of the 25 native fader captures. No
desktop screenshots, image synthesis, or audio are involved. The native test
checks engine state separately. Here we verify the actual on-screen index.
"""
from __future__ import annotations

import argparse
import json
from pathlib import Path

import numpy as np
from PIL import Image


# Expected x coordinates from the script, in logical px. In precision mode
# only one tenth of the horizontal delta should be applied.
FIRST = 72
LAST = 1168
FINE = 830 + (468 - 830) * 0.1
TIMES = {
    0: FIRST + (LAST - FIRST) / 6,
    9: FIRST + (LAST - FIRST) / 6,
    10: 406,
    11: 830,
    12: 830,
    13: FINE,
    14: FINE,
    15: FINE,
    21: LAST,
    22: FIRST,
    23: 582,
    24: 582,
}
VOLUMES = {1: 997, 2: 997, 3: 931, 4: 974, 5: 974, 7: 911, 8: 974}


def verify(folder: Path) -> dict:
    files = {}
    for path in sorted(folder.glob("faders-*-f??-*.png")):
        number = int(path.name.split("-")[2][1:])
        if number in files:
            raise ValueError(f"Multiple frames for {number} in {folder}")
        files[number] = path
    if set(files) != set(range(25)):
        raise ValueError(f"Incomplete set of fader frames in {folder}")
    dark = files[0].name.startswith("faders-dark-")
    polarity = 1 if dark else -1
    checks = {}
    offsets = []
    with Image.open(files[0]) as first:
        width, height = first.size
    sx, sy = width / 1240, height / 820

    def check(key, passed):
        checks[key] = bool(passed)

    def row_of(y):
        return round(y * sy)

    def pos(x):
        return round(x * sx)

    data = {}
    # Keep just the bottom of the window. The same frame wraps both rails.
    base = row_of(721)
    for number, path in files.items():
        with Image.open(path) as frame:
            if frame.size != (width, height):
                raise ValueError(f"Frame dimensions changed in {path}")
            data[number] = np.asarray(frame.convert("L"), dtype=np.float32)[base:].copy()

    for name, marks, y in (("seek", TIMES, 802), ("volume", VOLUMES, 766)):
        cy = row_of(y) - base
        for number, x in marks.items():
            cx = pos(x)
            v = data[number][cy - 2:cy + 3].mean(axis=0) * polarity
            radius = max(1, pos(1.6))
            reach = max(radius + 1, pos(3.2))
            ix = cx - radius + v[cx - radius:cx + radius + 1].argmax()
            deviation = abs(ix + 0.5 - x * sx)
            depth = v[ix] - max(v[cx - reach], v[cx + reach])
            offsets.append(float(deviation))
            # An elapsed segment without a thumb cannot pass the bilateral
            # index test, even when its colour matches that of the inscription.
            check(f"{name}_index_{number:02d}", depth > 55 and deviation <= 1.55 * sx)

    cy = row_of(802) - base
    rest = data[0]

    def stroke_strength(x):
        ix = pos(x)
        strip = rest[cy - row_of(5):cy + row_of(5) + 1, ix - 8:ix + 9].mean(axis=1)
        bg = (strip[:2].mean() + strip[-2:].mean()) * 0.5
        return float(((strip - bg) * polarity).max())

    elapsed, remaining = stroke_strength(125), stroke_strength(1034)
    check("remaining_wall_visible", remaining > 22)
    check("progress_distinct", elapsed > 98 and elapsed > remaining * 1.5)

    def delta(a, b, x, y, r=8, h=10):
        ix, iy = pos(x), row_of(y) - base
        region = np.s_[iy - row_of(h):iy + row_of(h), ix - pos(r):ix + pos(r)]
        return float(np.abs(data[a][region] - data[b][region]).mean())

    check("volume_press_feedback", delta(1, 2, 997, 766) > 2.0)
    check("seek_press_feedback", delta(13, 15, FINE, 802) > 2.0)
    check("mute_changes_speaker", delta(7, 8, 878, 766, 10, 10) > 3.0)
    check("inspection_has_a_cursor", delta(0, 9, 406, 802, 2, 6) > 6.0)
    check("drag_anchor_clears", delta(13, 15, TIMES[0], 802, 2, 6) > 5.0)
    return {
        "folder": str(folder), "frames": len(files), "tests": len(checks),
        "failed": [key for key, passed in checks.items() if not passed],
        "peak_index_error_px": round(max(offsets), 3),
        "progress_contrast_luma": round(elapsed, 2),
        "wall_contrast_luma": round(remaining, 2),
    }


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("folders", type=Path, nargs="+")
    args = parser.parse_args()
    results = [verify(folder) for folder in args.folders]
    print(json.dumps(results, indent=2))
    raise SystemExit(int(any(result["failed"] for result in results)))
