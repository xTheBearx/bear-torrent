#!/usr/bin/env python3
"""Write the list of source files at the end of docs/CODE-MAP.md.

Each file is listed with the first sentence of its own description. Run with
--check to fail when the list is out of date or a file has no description.
"""

import argparse
import ast
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
MAP = Path("docs/CODE-MAP.md")
MARK = "<!-- integration/code_map.py writes what follows. -->\n"
FOLDERS = ("src", "integration", "packaging")
COMMENTS = {".rs": "//!", ".sh": "#", ".ps1": "#", ".nsi": ";"}


def sources(root):
    found = [root / "build.rs"]
    for folder in FOLDERS:
        found += (root / folder).rglob("*")
    wanted = {*COMMENTS, ".py"}
    return sorted(
        (p for p in found if p.suffix in wanted and p.is_file()),
        key=lambda p: p.relative_to(root).as_posix(),
    )


def comment_block(lines, mark):
    """The first comment of a file, after a #! line."""
    block = []
    for line in lines:
        line = line.strip()
        if line.startswith("#!") and mark == "#":
            continue
        if not line.startswith(mark):
            break
        text = line.removeprefix(mark).strip()
        if not text:
            break
        block.append(text)
    return " ".join(block)


def first_sentence(path):
    text = path.read_text(encoding="utf-8")
    if path.suffix == ".py":
        doc = ast.get_docstring(ast.parse(text)) or ""
        block = " ".join(doc.split("\n\n")[0].split())
    else:
        block = comment_block(text.splitlines(), COMMENTS[path.suffix])
    return re.split(r"(?<=\.)\s", block, maxsplit=1)[0]


def listing(root):
    lines = ["", "| File | What it holds |", "|---|---|"]
    for path in sources(root):
        name = path.relative_to(root).as_posix()
        sentence = first_sentence(path)
        if not sentence:
            raise ValueError(f"{name} has no description at its start.")
        lines.append(f"| `{name}` | {sentence.replace('|', chr(92) + '|')} |")
    return "\n".join(lines) + "\n"


def current(root):
    """The map as it should be: the part written by hand, then the list."""
    text = (root / MAP).read_text(encoding="utf-8")
    hand, mark, _ = text.partition(MARK)
    if not mark:
        raise ValueError(f"{MAP} lacks its marker line.")
    return hand + mark + listing(root)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    text = current(ROOT)
    path = ROOT / MAP
    if not args.check:
        path.write_text(text, encoding="utf-8", newline="\n")
    elif path.read_text(encoding="utf-8") != text:
        sys.exit(
            f"{MAP} is out of date. Run python3 integration/code_map.py."
        )


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError) as error:
        sys.exit(f"Code map failed. {error}")
