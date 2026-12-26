"""Validate the GPUI lyric-picker masks against their intrinsic view boxes.

Cubic extrema are taken from fontTools. Ellipses use their exact rotated
radii. This checks source geometry; material readback is a separate test.
"""
from __future__ import annotations
import json
from math import cos, sin, radians, hypot, isfinite
from pathlib import Path
import re
import xml.etree.ElementTree as ET

from fontTools.pens.boundsPen import BoundsPen
from fontTools.svgLib.path import parse_path


SCENES = Path(__file__).resolve().parents[2] / "apps" / "forma-hifi" / "resources" / "scenes"


def walk(node, stroke="none", weight=1.0, rotation=None):
    attributes = node.attrib
    stroke = attributes.get("stroke", stroke)
    weight = float(attributes.get("stroke-width", weight))
    if "transform" in attributes:
        transform = re.fullmatch(r"rotate\(([^)]+)\)", attributes["transform"])
        if not transform or rotation:
            raise ValueError(f"Unsupported transform {attributes['transform']}")
        deg, ox, oy = map(float, transform[1].replace(",", " ").split())
        rotation = radians(deg), ox, oy
    kind = node.tag.split("}")[-1]
    if kind in {"g", "svg"}:
        for child in node:
            yield from walk(child, stroke, weight, rotation)
        return
    if kind == "path":
        if rotation:
            raise ValueError("This set has no rotated paths. Check geometry before adding one.")
        pen = BoundsPen(None)
        parse_path(attributes["d"], pen)
        if not pen.bounds:
            raise ValueError("Empty mask")
        x0, y0, x1, y1 = pen.bounds
    elif kind in {"circle", "ellipse"}:
        x, y = float(attributes["cx"]), float(attributes["cy"])
        if kind == "circle":
            rx = ry = float(attributes["r"])
        else:
            rx, ry = float(attributes["rx"]), float(attributes["ry"])
        if rotation:
            angle, ox, oy = rotation
            c, s = cos(angle), sin(angle)
            dx, dy = x - ox, y - oy
            x, y = ox + c * dx - s * dy, oy + s * dx + c * dy
            rx, ry = hypot(rx * c, ry * s), hypot(rx * s, ry * c)
        x0, y0, x1, y1 = x - rx, y - ry, x + rx, y + ry
    else:
        raise ValueError(f"Unexpected element {kind}")
    radius = 0.5 * weight if stroke != "none" else 0.0
    yield x0 - radius, y0 - radius, x1 + radius, y1 + radius


def check(svg):
    root = ET.parse(svg).getroot()
    x, y, w, h = map(float, root.attrib["viewBox"].split())
    pieces = list(walk(root))
    if not pieces or not all(isfinite(v) for box in pieces for v in box):
        raise ValueError(f"Invalid contours in {svg}")
    clearance = min(min(a - x, b - y, x + w - c, y + h - d) for a, b, c, d in pieces)
    return {"shapes": len(pieces), "min_margin": round(clearance, 4), "inside": clearance >= -1e-5}


if __name__ == "__main__":
    entries = {f.name: check(f) for f in sorted(SCENES.glob("*.svg"))}
    for name in entries:
        if name.endswith("-small.svg") and name.replace("-small.svg", ".svg") not in entries:
            raise ValueError(f"Missing full-size counterpart of {name}")
    failures = [name for name, result in entries.items() if not result["inside"]]
    print(json.dumps({"files": len(entries), "shapes": sum(item["shapes"] for item in entries.values()),
                      "failed": failures, "results": entries}, indent=2))
    raise SystemExit(int(not entries or bool(failures)))
