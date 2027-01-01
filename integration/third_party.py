#!/usr/bin/env python3
"""Write THIRD-PARTY.txt, the licences of what the program ships from others.

Run without arguments to write the file, or with --check to fail when it is
out of date. It reads `cargo metadata` and the licence files of each crate.
"""

import argparse
import json
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "THIRD-PARTY.txt"
TARGETS = (
    "x86_64-unknown-linux-gnu",
    "aarch64-unknown-linux-gnu",
    "x86_64-pc-windows-msvc",
    "aarch64-pc-windows-msvc",
    "x86_64-apple-darwin",
    "aarch64-apple-darwin",
)
LICENCE_NAME = re.compile(
    r"(?i)(licen[cs]e|copying|notice|unlicense|copyright|ofl|ufl)|.*licen[cs]e"
)
# Folders of a crate that hold licences of what it carries inside.
INNER = ("fonts", "aws-lc", "aws-lc/third_party/fiat")

MIT = """Permission is hereby granted, free of charge, to any person obtaining a
copy of this software and associated documentation files (the "Software"), to
deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or
sell copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE."""

ZLIB = """This software is provided 'as-is', without any express or implied
warranty. In no event will the authors be held liable for any damages arising
from the use of this software.

Permission is granted to anyone to use this software for any purpose,
including commercial applications, and to alter it and redistribute it freely,
subject to the following restrictions:

1. The origin of this software must not be misrepresented; you must not claim
   that you wrote the original software. If you use this software in a
   product, an acknowledgment in the product documentation would be
   appreciated but is not required.
2. Altered source versions must be plainly marked as such, and must not be
   misrepresented as being the original software.
3. This notice may not be removed or altered from any source distribution."""


def metadata(target):
    command = ["cargo", "metadata", "--format-version", "1", "--locked"]
    command += ["--filter-platform", target]
    result = subprocess.run(
        command, cwd=ROOT, check=True, capture_output=True, encoding="utf-8"
    )
    return json.loads(result.stdout)


def linked(data):
    """Packages reached from the program through normal dependencies."""
    nodes = {node["id"]: node for node in data["resolve"]["nodes"]}
    root = data["resolve"]["root"]
    seen, waiting = {root}, [root]
    while waiting:
        for dep in nodes[waiting.pop()]["deps"]:
            normal = any(k["kind"] is None for k in dep["dep_kinds"])
            if normal and dep["pkg"] not in seen:
                seen.add(dep["pkg"])
                waiting.append(dep["pkg"])
    packages = {p["id"]: p for p in data["packages"]}
    return [packages[i] for i in seen if i != root]


def shipped():
    found = {}
    for target in TARGETS:
        for package in linked(metadata(target)):
            found[package["name"], package["version"]] = package
    return [found[key] for key in sorted(found)]


def text_of(path):
    text = path.read_text(encoding="utf-8", errors="replace")
    lines = text.splitlines()
    return "\n".join(line.rstrip() for line in lines).strip("\n")


def is_licence(path):
    if path.suffix in {".rs", ".py"} or not path.is_file():
        return False
    return bool(LICENCE_NAME.match(path.name))


def licence_files(package):
    folder = Path(package["manifest_path"]).parent
    folders = [folder / inner for inner in ("", *INNER)]
    for where in filter(Path.is_dir, folders):
        for path in sorted(where.iterdir(), key=lambda p: p.name):
            if is_licence(path):
                yield text_of(path)


def fallback(package):
    """The standard terms for a crate published without a licence file."""
    expression = package["license"] or ""
    if "Apache-2.0" in expression:
        return text_of(ROOT / "vendor/librqbit/LICENSE")
    owners = ", ".join(package["authors"]) or f"the {package['name']} authors"
    if "MIT" in expression:
        return f"MIT License\n\nCopyright (c) {owners}\n\n{MIT}"
    if expression == "Zlib":
        return f"zlib License\n\nCopyright (c) {owners}\n\n{ZLIB}"
    if expression == "BSL-1.0":
        # Its terms do not ask for a notice with compiled programs.
        return None
    raise ValueError(
        f"No licence text for {package['name']} ({expression}). Add it here."
    )


def grouped(packages):
    """Each licence text with the packages that carry it, once per wording."""
    texts, names = {}, {}
    for package in packages:
        own = list(licence_files(package))
        for text in own or filter(None, [fallback(package)]):
            # The same words laid out differently are the same licence.
            key = " ".join(text.split())
            texts.setdefault(key, text)
            name = f"{package['name']} {package['version']}"
            names.setdefault(key, {})[name] = None
    groups = [(list(names[key]), text) for key, text in texts.items()]
    return sorted(groups)


def listing(packages):
    lines = []
    for p in packages:
        vendored = p["source"] is None
        note = " (modified by Bear Torrent, in vendor/)" if vendored else ""
        lines.append(
            f"{p['name']} {p['version']}{note}\n"
            f"    {p['license']}\n"
            f"    {p['repository'] or p['homepage'] or 'crates.io'}"
        )
    return "\n".join(lines)


def heading(title):
    return f"\n\n{'=' * 72}\n{title}\n{'=' * 72}\n\n"


def document(packages):
    parts = [
        "Bear Torrent includes the work of others, under the licences below.\n"
        "integration/third_party.py writes this file. Do not edit it.",
        heading("Fonts: Inter and JetBrains Mono NL"),
    ]
    for name in ("OFL-Inter.txt", "OFL-JetBrainsMonoNL.txt"):
        parts.append(text_of(ROOT / "assets/fonts" / name) + "\n\n")
    parts += [heading("Libraries"), listing(packages)]
    parts.append(heading("Licence texts"))
    for names, text in grouped(packages):
        parts.append(f"--- For {', '.join(names)}\n\n{text}\n\n")
    return "".join(parts).rstrip() + "\n"


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true")
    args = parser.parse_args()
    text = document(shipped())
    if not args.check:
        OUTPUT.write_text(text, encoding="utf-8", newline="\n")
    elif not OUTPUT.is_file() or OUTPUT.read_text(encoding="utf-8") != text:
        sys.exit(
            "THIRD-PARTY.txt is out of date. "
            "Run python3 integration/third_party.py."
        )


if __name__ == "__main__":
    main()
