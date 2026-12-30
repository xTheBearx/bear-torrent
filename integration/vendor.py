#!/usr/bin/env python3
"""Check local Cargo overrides and compare them with an unpacked upstream crate."""

import argparse
import hashlib
from pathlib import Path
import subprocess
import sys
import tomllib

ROOT = Path(__file__).resolve().parents[1]


def read(path):
    with path.open("rb") as f:
        return tomllib.load(f)


def fingerprint(folder, *, published=False):
    """Include names and bytes, with stable text line endings across Git checkouts."""
    tree = hashlib.sha256()
    for path in sorted(folder.rglob("*"), key=lambda p: p.relative_to(folder).as_posix()):
        if path.is_symlink():
            raise ValueError(f"Unexpected symlink in {folder.name} at {path}")
        # Cargo writes this marker after unpacking. It is outside the published archive.
        if published and path == folder / ".cargo-ok":
            continue
        if path.is_dir():
            continue
        data = path.read_bytes()
        if path.suffix in {".rs", ".md", ".toml"} or path.name == "LICENSE":
            data = data.replace(b"\r\n", b"\n")
        tree.update(path.relative_to(folder).as_posix().encode("utf-8") + b"\0")
        tree.update(hashlib.sha256(data).digest())
    return tree.hexdigest()


def verify(root):
    """Check every override, including the package actually selected by Cargo.lock."""
    inventory = read(root / "integration/vendor.toml")
    patches = read(root / "Cargo.toml")["patch"]["crates-io"]
    folders = {p.name for p in (root / "vendor").iterdir() if p.is_dir()}
    for label, names in [("Cargo.toml patches", patches.keys()), ("vendor folders", folders)]:
        mismatch = sorted(inventory.keys() ^ names)
        if mismatch:
            raise ValueError(f"{label} disagree with integration/vendor.toml for {', '.join(mismatch)}")

    packages = read(root / "Cargo.lock")["package"]
    for name, entry in inventory.items():
        if patches[name].get("path") != f"vendor/{name}":
            raise ValueError(f"Expected {name} to use vendor/{name} in Cargo.toml")
        folder = root / "vendor" / name
        if folder.is_symlink():
            raise ValueError(f"Unexpected symlink for {name}")
        manifest = read(folder / "Cargo.toml")["package"]
        if manifest["name"] != name or any(
            manifest[key] != entry[key] for key in ("version", "repository")
        ):
            raise ValueError(f"Check the upstream name, version and repository for {name}")
        locked = [(p["version"], p.get("source")) for p in packages if p["name"] == name]
        if locked != [(entry["version"], None)]:
            raise ValueError(f"Cargo.lock must select only the local copy of {name} {entry['version']}")
        if fingerprint(folder) != entry["sha256"]:
            raise ValueError(f"{name} changed. Review the diff and follow docs/VENDOR.md.")
    return [name for name, entry in inventory.items() if entry["library_tests"]]


def compare(root, upstream, stat):
    """Git returns 1 when the upstream and patched trees differ, as expected."""
    package = read(upstream / "Cargo.toml")["package"]
    name = package["name"]
    record = read(root / "integration/vendor.toml").get(name)
    if not record or package["version"] != record["version"]:
        raise ValueError("Supply an unpacked crate at the version listed in integration/vendor.toml.")
    if fingerprint(upstream, published=True) != record["published_sha256"]:
        raise ValueError(f"Upstream files differ from the published {name} baseline. Check the source.")
    result = subprocess.run([
        "git", "--no-pager", "diff", "--no-index", "--no-ext-diff", "--no-textconv",
        "--ignore-cr-at-eol", *(["--stat"] if stat else []), "--",
        str(upstream.resolve()), str(root / "vendor" / name),
    ])
    if result.returncode not in (0, 1):
        result.check_returncode()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    commands = parser.add_subparsers(dest="action")
    diff = commands.add_parser("diff", help="Compare an unpacked crate with the local patch")
    diff.add_argument("upstream", type=Path)
    diff.add_argument("--stat", action="store_true")
    hashes = commands.add_parser("fingerprints", help="Show local or published tree fingerprints")
    hashes.add_argument("--published", type=Path, help="An unpacked published crate directory")
    args = parser.parse_args()
    if args.action == "diff":
        compare(ROOT, args.upstream, args.stat)
    elif args.action == "fingerprints" and args.published:
        package = read(args.published / "Cargo.toml")["package"]
        print(package["name"], package["version"], fingerprint(args.published, published=True))
    elif args.action == "fingerprints":
        for folder in sorted((ROOT / "vendor").iterdir()):
            if folder.is_dir():
                print(folder.name, fingerprint(folder))
    else:
        verify(ROOT)
        print("The overrides, manifests, lockfile and vendored sources match the inventory.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        sys.exit(f"Vendor check failed. {error}")
