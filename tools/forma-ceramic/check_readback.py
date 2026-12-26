"""Check the actual Windows readbacks, including a press on the caption.

Run with one or more capture directories. Each contains stills.log and
stills/*.png from render_iridescent_choices. No desktop coordinates needed.
"""

import argparse
import json
import math
from pathlib import Path
import re
import sys

import numpy as np
from PIL import Image


def location(log: str, key: str) -> tuple[float, ...]:
    line = next(line for line in log.splitlines() if f"{key} Bounds" in line)
    return tuple(map(float, re.findall(r"([\d.]+)px", line)[:4]))


def check_targets(directory: Path, log: str) -> tuple[dict, dict]:
    # Compare each key to itself. Different glass backdrops can shift the
    # whole frame, so avoid any absolute white or graphite threshold.
    keys = {name: location(log, f"Area({name})") for name in ("Settings", "Navigation")}
    values = {name: {} for name in keys}
    for step in ("00", "01", "05", "14", "15", "16"):
        path, = (directory / "stills").glob(f"choices-*-{step}-*.png")
        with Image.open(path) as frame:
            sx, sy = frame.width / 1240, frame.height / 820
            pixels = np.asarray(frame)
            for name, (x, y, width, height) in keys.items():
                left, right = (round((x + u * width) * sx) for u in (0.17, 0.83))
                top, bottom = round(y * sy), round((y + height) * sy)
                rows = pixels[top:bottom, left:right, :3].mean(axis=1) @ [0.2126, 0.7152, 0.0722]
                n = max(2, round(sy * 3.2))
                values[name][step] = {
                    "upper": round(float(rows[1:n + 1].mean()), 2),
                    "lower": round(float(rows[-n - 1:-1].mean()), 2),
                }
    checks = {}
    for name, down, up in [
        ("Settings", ("01", "05", "16"), ("00", "14", "15")),
        ("Navigation", ("14", "15"), ("00", "01", "05", "16")),
    ]:
        row = values[name]
        baseline = min(row[i]["upper"] for i in up)
        checks[f"{name}_shadows_while_selected"] = all(
            row[i]["upper"] + 3.0 < baseline for i in down
        )
        checks[f"{name}_rises_on_other_choice"] = all(
            abs(row[i]["upper"] - row["00"]["upper"]) < 2.0 for i in up
        )
    return values, checks


def check(directory: Path, matrix: bool = False) -> dict:
    log = (directory / "stills.log").read_text(encoding="utf-8-sig")
    if "test result: ok. 1 passed" not in log:
        raise ValueError(f"Missing successful native run at {directory}")
    x, y, width, height = location(log, "Sample(3)")
    samples = {}
    for step in ("02", "03", "04", "05", "06", "11", "12", "13", "16"):
        path, = (directory / "stills").glob(f"choices-*-{step}-*.png")
        with Image.open(path) as frame:
            # GPUI logs the entire logical focus rectangle. Stay clear of
            # corners, the focus stroke, the 3 dp inset and the 24 dp legend.
            sx, sy = frame.width / 1240, frame.height / 820
            left = round((x + 0.20 * width) * sx)
            right = round((x + 0.80 * width) * sx)
            top = math.floor((y + 3) * sy)
            bottom = round((y + height - 27) * sy)
            rgb = np.asarray(frame)[top:bottom, left:right, :3]
            rows = rgb.mean(axis=1) @ [0.2126, 0.7152, 0.0722]
            n = max(2, round(2.5 * sy))
            samples[step] = {
                "upper": float(rows[1:n + 1].mean()),
                "centre": float(rows[len(rows) // 3:2 * len(rows) // 3].mean()),
                "lower": float(rows[-n - 1:-1].mean()),
            }

    def value(step, key="upper"):
        return samples[step][key]

    press = value("02") - value("03")
    retained = value("02") - value("05")
    recovered = value("06") - value("05")
    after_cancel = abs(value("13") - value("05"))
    after_switch = abs(value("16") - value("05"))
    middle = abs(value("02", "centre") - value("03", "centre"))
    # Compare the same swatch, at the same location, to itself. The backdrop
    # and the two finishes have different brightness and highlight response.
    checks = {
        "caption_depresses_swatch": press > 3,
        "held_does_not_tint_centre": middle < 2,
        "release_keeps_shadow": retained > 0.50 * press,
        "other_choice_releases_swatch": recovered > 0.50 * press,
        "drag_out_preserves_choice": after_cancel < 1.5,
        "return_preserves_choice": after_switch < 1.5,
    }
    report = {
        "name": directory.name,
        "checks": checks,
        "sRGB_luma": {
            step: {k: round(v, 2) for k, v in row.items()} for step, row in samples.items()
        },
    }
    if matrix:
        report["target_keys"], target_checks = check_targets(directory, log)
        checks.update(target_checks)
    return report


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directories", nargs="+", type=Path)
    parser.add_argument("--matrix", action="store_true", help="also check the ceramic target keys")
    args = parser.parse_args()
    results = [check(path, args.matrix) for path in args.directories]
    print(json.dumps(results, indent=2))
    sys.exit(0 if all(all(r["checks"].values()) for r in results) else 1)
