"""Check native render_frameless_motion PNGs without editing or resampling them.

Pass one or more capture roots containing intro/ and/or rail/, or these
directories themselves. Reports JSON to stdout and exits 1 on any failure.
Distances use the 1550 x 1025 (125%) reference, errors are 8-bit RGB units.
"""

import argparse
import json
from pathlib import Path
import sys

import numpy as np
from PIL import Image


# The heading gaps are real layout space, not extra settings rows.
ROWS = np.array([194, 232, 307, 345, 420, 458, 496]) * 1.25
AXIS = 120
STOPS = {f"selector-{i}": i for i in range(len(ROWS))}
RAIL = {
    **STOPS, "00-rest": 2, "02-rail-down": 2, "reversed-4": 4,
    "cancelled-4": 4, "reselect-2": 2, "settled-2": 2, "transit-0": None,
}
DRAG = {"grip-2": 2, "drag-4": 4, "dropped-4": 4, "outside-4": 4, "channel-2": 2}
# These are the previously selected rows, held until a click is committed.
# The first press (on row 1) is already present in the original capture.
PRESSES = {f"press-{i}": old for i, old in [(0, 1), (2, 4), (3, 0), (4, 3), (5, 4), (6, 5)]}

# The play/pause key intentionally has a ceramic face. The seven surrounding
# buttons should change only inside their glyphs. Stop before the queue opens.
BUTTONS = {
    "next": (664, ["07", "08", "09", "10", "11", "15"]),
    "shuffle": (532, ["20", "21", "22", "23", "24", "25"]),
    "previous": (576, ["15", "16", "17", "18"]),
    "repeat": (708, ["25", "26", "27"]),
    "favorite": (266, ["27", "28", "29", "30"]),
    "volume": (878, ["30", "31", "32", "33", "34"]),
    "queue": (1074, ["34", "35", "36"]),
}
INTRO_RAIL = {f"{i:02}" for i in range(8)}


class Region:
    """Retain just the sampled areas, mapping pixel centres to reference units."""

    def __init__(self, size, left, top, right, bottom):
        w, h = size
        x = (np.arange(w) + 0.5) * (1550 / w)
        y = (np.arange(h) + 0.5) * (1025 / h)
        xs, ys = slice(*x.searchsorted([left, right])), slice(*y.searchsorted([top, bottom]))
        self.x, self.y = x[xs], y[ys]
        self.roi = (ys, xs, slice(3))
        self.frames = {}

    def add(self, key, pixels):
        self.frames[key] = pixels[self.roi].astype(np.float32)


def delta(a, b):
    return np.abs(a - b).mean(axis=-1)


def check_blank(side, rest, checks, values):
    # Even the longest Chinese caption ends before x=241. Include the top and
    # bottom edges of each hit rectangle so a border alone is detectable.
    strip = (side.x >= 246) & (side.x < 285)
    ref = side.frames[rest][:, strip]
    change = np.maximum.reduce([delta(a[:, strip], ref) for a in side.frames.values()])
    means, tails = [], []
    for y in ROWS:
        patch = change[np.abs(side.y - y) < 23.5]
        means.append(float(patch.mean()))
        tails.append(float(np.quantile(patch, 0.99)))
    values["row_blank_mae"] = [round(x, 3) for x in means]
    values["row_blank_p99"] = [round(x, 3) for x in tails]
    checks["seven_rows_stay_unframed"] = max(means) < 1.5 and max(tails) < 5


def check_buttons(dock, checks, values):
    values["buttons"] = {}
    for name, (logical_x, keys) in BUTTONS.items():
        r = np.hypot(dock.x - logical_x * 1.25, dock.y[:, None] - 766 * 1.25)
        core, ring = r <= 13, (r >= 17) & (r <= 24)
        start = dock.frames[keys[0]][ring]
        change = np.maximum.reduce([delta(dock.frames[k][ring], start) for k in keys[1:]])
        mean, p95 = float(change.mean()), float(np.quantile(change, 0.95))
        checks[f"{name}_clear_surround"] = mean < 1.5 and p95 < 4
        item = values["buttons"][name] = {"ring_mae": round(mean, 3), "ring_p95": round(p95, 3)}
        if name not in ("next", "shuffle"):
            continue

        def measure(stage, a, b, returns=False):
            # Demand a visible change across multiple strokes. A tiny shadow
            # or a handful of hot pixels cannot pass.
            diff = delta(dock.frames[a][core], dock.frames[b][core])
            mae = float(diff.mean())
            item[stage] = round(mae, 3)
            checks[f"{name}_{stage}"] = (
                mae < 1.5 if returns else mae > 5 and float((diff > 24).mean()) > 0.04
            )

        # A down frame that simply drops the hover highlight must not pass.
        rest, hover, down = keys[:3]
        measure("press", hover, down)
        measure("press_from_rest", rest, down)
        if name == "next":
            measure("drag_releases", "09", "10")
            measure("cancel_restores", "07", "11", returns=True)
            measure("click_restores_hover", "08", "15", returns=True)
        else:
            measure("release", "22", "23")
            measure("release_latches", "21", "23")
            measure("latched", "20", "24")
            measure("off_restores_hover", "21", "25", returns=True)


def locate_cap(frame, empty, x, y):
    # The centre cut is darker than the ceramic in light mode, lighter in
    # dark mode. Find it directly on each frame to also catch a stationary
    # duplicate that would disappear in a temporal difference.
    trace = frame[:, np.abs(x - AXIS) <= 3].mean(axis=(1, 2))
    pitch = y[1] - y[0]
    offsets = np.arange(-round(7 / pitch), round(7 / pitch) + 1)
    shoulder = (np.abs(offsets * pitch) >= 3).astype(float)
    contrast = np.abs(trace - np.convolve(trace, shoulder / shoulder.sum(), mode="same"))
    contrast[(y < ROWS[0] - 5) | (y > ROWS[-1] + 5)] = 0
    peaks = contrast >= max(48, 0.60 * float(contrast.max()))
    if not peaks.any():
        return None, False
    centre = float(np.average(y[peaks], weights=contrast[peaks]))

    # The median across all seven stops contains the bare channel. Its width
    # can change without changing the cap, so measure the moving body only.
    residual = delta(frame, empty)
    profile = residual.mean(axis=1)
    height = float(np.count_nonzero(profile > 1.5) * pitch)
    stray = float(profile[np.abs(y - centre) > 20].max())
    mass = np.maximum(residual - 1, 0).sum(axis=0)
    aligned = mass.sum() > 0 and abs(np.average(x, weights=mass) - AXIS) <= 3
    one = np.ptp(y[peaks]) < 4 and aligned and 14 <= height <= 36 and stray < 2
    return centre, bool(one)


def check_selector(side, expected, checks, values):
    stops = np.stack([side.frames[key] for key in STOPS])
    static = np.median(stops, axis=0)
    x, y = side.x, side.y
    axis = np.abs(x - AXIS)
    inside = (y > ROWS[0] + 6) & (y < ROWS[-1] - 6)
    groove = static[inside][:, axis <= 2].mean(axis=1)
    glass = static[inside][:, (axis > 11) & (axis < 16)].mean(axis=1)
    slot = float(np.quantile(delta(groove, glass), 0.1))
    checks["continuous_channel"] = slot > 2.5
    values["channel_contrast_p10"] = round(slot, 2)
    values["selector_y"] = {}
    values["pressed_caption_mae"] = {}
    body, text = axis < 16, (x > 137) & (x < 241)
    empty = static[:, body]
    for label, row in expected.items():
        frame = side.frames[label]
        centre, single = locate_cap(frame[:, body], empty, x[body], y)
        values["selector_y"][label] = None if centre is None else round(centre, 2)
        if row is None:
            # A retarget interrupts this long crossing. Timing varies on CPU
            # and GPU, and reduced motion may already be at the destination.
            aligned = centre is not None and ROWS[0] - 3 <= centre < ROWS[-1] - 3
        else:
            aligned = centre is not None and abs(centre - ROWS[row]) <= 3
        checks[f"single_cap_{label}"] = bool(single and aligned)
        if row is not None:
            # The live text selection must stay on the original page until
            # release, even when the dragged knob has reached a different row.
            selected = 2 if label == "drag-4" else row
            ink = delta(frame[:, text], static[:, text])
            scores = [float(ink[np.abs(y - cy) < 15].mean()) for cy in ROWS]
            checks[f"caption_{label}"] = scores[selected] > max(7, 1.6 * sorted(scores)[-2])
            if label == "02-rail-down" or label in PRESSES:
                target = 1 if label == "02-rail-down" else int(label[-1])
                values["pressed_caption_mae"][target] = round(scores[target], 3)
                checks[f"press_changes_ink_{target}"] = scores[target] > 0.5

    def change(a, b, row):
        mask = np.ix_(np.abs(y - ROWS[row]) <= 18, body)
        return float(delta(side.frames[a][mask], side.frames[b][mask]).mean())

    press = change("selector-2", "reselect-2", 2)
    rest = change("00-rest", "settled-2", 2)
    checks["reselect_press_visible"] = press > 0.5
    checks["reselect_returns_to_rest"] = rest < 1.5
    values["reselect_mae"] = {"press": round(press, 3), "rest": round(rest, 3)}
    if "grip-2" in expected:
        grip = change("settled-2", "grip-2", 2)
        checks["direct_grip_visible"] = grip > 0.5
        values["direct_grip_mae"] = round(grip, 3)


def check(folder: Path, kind: str, prefix: str) -> dict:
    paths = {}
    for path in folder.glob(prefix + "*.png"):
        label = path.stem[len(prefix):]
        key = label.split("-", 1)[0] if kind == "intro" else label
        if key in paths:
            raise ValueError(f"duplicate capture {key} in {folder}")
        paths[key] = path
    expected = dict(RAIL)
    # A partial optional sequence is a failed capture, not an older pass.
    for group in (DRAG, PRESSES):
        if group.keys() & paths.keys():
            expected.update(group)
    buttons = {key for _, names in BUTTONS.values() for key in names}
    required = INTRO_RAIL | buttons if kind == "intro" else set(expected)
    missing = required - paths.keys()
    if missing:
        raise ValueError(f"{prefix} missing {', '.join(sorted(missing))} in {folder}")

    with Image.open(paths[min(required)]) as first:
        size = first.size
    w, h = size
    if w < 775 or abs(w * 820 / 1240 - h) > 2:
        raise ValueError(f"unexpected native viewport {size} in {folder}")
    side = Region(size, 104, 210, 286, 650)
    dock = Region(size, 302, 930, 1372, 986)
    for key in sorted(required):
        with Image.open(paths[key]) as frame:
            if frame.size != size or frame.mode not in ("RGB", "RGBA"):
                raise ValueError(f"inconsistent PNG size or format at {paths[key]}")
            pixels = np.asarray(frame)
            if kind == "rail" or key in INTRO_RAIL:
                side.add(key, pixels)
            if kind == "intro" and key in buttons:
                dock.add(key, pixels)

    checks, values = {}, {}
    check_blank(side, "00" if kind == "intro" else "00-rest", checks, values)
    if kind == "intro":
        check_buttons(dock, checks, values)
    else:
        check_selector(side, expected, checks, values)
    return {
        "directory": str(folder), "capture": prefix.rstrip("-"), "size": size,
        "checks": checks, "measurements": values, "ok": all(checks.values()),
    }


def run(root: Path) -> list[dict]:
    results = []
    for kind, family in (("intro", "relief"), ("rail", "selector")):
        folder = root / kind
        if not folder.is_dir() and root.name == kind:
            folder = root
        if not folder.is_dir():
            continue
        found = False
        for theme in ("light", "dark"):
            prefix = f"{family}-{theme}-"
            if not any(folder.glob(prefix + "*.png")):
                continue
            found = True
            try:
                results.append(check(folder, kind, prefix))
            except (OSError, ValueError) as error:
                results.append({"directory": str(folder), "error": str(error), "ok": False})
        if not found:
            results.append({"directory": str(folder), "error": "no matching captures", "ok": False})
    return results or [{"directory": str(root), "error": "no intro/ or rail/", "ok": False}]


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directories", type=Path, nargs="+")
    args = parser.parse_args()
    reports = [report for path in args.directories for report in run(path)]
    print(json.dumps(reports, indent=2))
    sys.exit(0 if all(r["ok"] for r in reports) else 1)
