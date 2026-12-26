"""List untranslated literal UI calls and flag invalid built-in language rows.

Run with Python 3.10+ from anywhere. No network, compiler, or packages needed.
The scan is intentionally conservative. Variable labels and tables still
require manual review. No existing source, translations or user data are edited.
"""
from __future__ import annotations

import re
import sys
from pathlib import Path


HERE = Path(__file__).resolve().parent
APP = HERE.parents[1]
TABLES = {
    "interface": HERE / "interface.tsv",
    "formats": APP.parents[1] / "crates" / "forma-i18n-macros" / "formats.tsv",
}
CALL = re.compile(
    r'\b(text|tr|t|phrase|command_label|ui_format!)\s*\(\s*'
    r'"((?:[^"\\]|\\.)*)"\s*,\s*"((?:[^"\\]|\\.)*)"'
)


def fields(template: str) -> tuple[list[str], list[str]]:
    """Keep implicit arguments in order. Named fields may move."""
    positional, named = [], []
    for token in re.findall(r"\{\{|\}\}|\{[^{}]*\}|[{}]", template):
        if token in ("{{", "}}"):
            continue
        if token in ("{", "}"):
            raise ValueError(f"unmatched brace in {template!r}")
        (positional if token == "{}" or token.startswith("{:") else named).append(token)
    return positional, sorted(named)


def read_table(kind: str) -> dict[tuple[str, str], list[str]]:
    path = TABLES[kind]
    rows = {}
    for number, raw in enumerate(path.read_text(encoding="utf-8").splitlines(), 1):
        if not raw or raw.startswith("#"):
            continue
        cols = raw.split("\t")
        location = f"{path.name}:{number}"
        if len(cols) != 3 and not (kind == "interface" and len(cols) == 4):
            raise ValueError(f"{location} unexpected number of columns")
        en, ja, de, *context = cols
        key = en, context[0] if context else ""
        if not en.strip() or key in rows:
            raise ValueError(f"{location} empty or duplicate key {key!r}")
        for language, value in (("ja", ja), ("de", de)):
            if value.strip() and fields(value) != fields(en):
                raise ValueError(f"{location} {language} changed placeholders in {en!r}")
        rows[key] = [ja, de]
    return rows


def collect() -> int:
    tables = {kind: read_table(kind) for kind in TABLES}
    missing = {}
    for path in sorted((APP / "src").rglob("*.rs")):
        source = path.read_text(encoding="utf-8")
        for match in CALL.finditer(source):
            call, zh, en = match.groups()
            kind = "formats" if call == "ui_format!" else "interface"
            catalog = tables[kind]
            row = catalog.get((en, zh), catalog.get((en, ""), ["", ""]))
            absent = [lang for lang, value in zip(("ja", "de"), row) if not value.strip()]
            if absent:
                number = source.count("\n", 0, match.start()) + 1
                origin = f"{path.relative_to(APP).as_posix()}:{number}"
                missing.setdefault((kind, en, zh), (origin, ",".join(absent)))
    for (kind, en, zh), (origin, languages) in missing.items():
        print(kind, languages, en, zh, origin, sep="\t")
    totals = ", ".join(f"{len(rows)} {kind}" for kind, rows in tables.items())
    print(f"{totals}, {len(missing)} untranslated literal pairs", file=sys.stderr)
    return int(bool(missing))


if __name__ == "__main__":
    sys.stdout.reconfigure(encoding="utf-8")
    try:
        sys.exit(collect())
    except ValueError as error:
        sys.exit(str(error))
