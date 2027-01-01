"""Check version and download contracts before building or publishing."""

import argparse
from pathlib import Path
import re
import subprocess
import tomllib

ROOT = Path(__file__).resolve().parents[1]
SUMS = {"SHA256SUMS", "SHA256SUMS.sig"}


def packages(version):
    for arch in ("x64", "arm64"):
        for suffix in ("-setup.exe", ".zip"):
            yield f"bear-torrent-{version}-windows-{arch}{suffix}"
        for ext in ("deb", "rpm", "tar.gz"):
            yield f"bear-torrent-{version}-linux-{arch}.{ext}"
    yield f"bear-torrent-{version}-macos.dmg"


def check_links(notes, version, expected):
    text = notes.replace("@VERSION@", version)
    links = re.findall(r"^\[([^\]]+)\]: @DOWNLOAD@/(\S+)$", text, re.M)
    refs = dict(links)
    used = set(re.findall(r"\]\[([^\]]+)\]", text))
    if len(links) != len(expected) or set(refs.values()) != expected:
        raise ValueError("Missing, duplicated or unexpected release download")
    if used != set(refs) or "@VERSION@" not in notes:
        raise ValueError("Invalid release notes references")
    for name, target in refs.items():
        if "-" in name and not name.endswith(("x64", "arm64")):
            raise ValueError(f"Unknown architecture for {name}")
        if "-" in name and name.split("-")[-1] not in target:
            raise ValueError(f"Wrong architecture for {name}")


def check(assets=None):
    manifest = tomllib.loads((ROOT / "Cargo.toml").read_text())
    version = manifest["package"]["version"]
    numbers = r"(?:0|[1-9][0-9]*)"
    if not re.fullmatch(rf"{numbers}\.{numbers}\.{numbers}", version):
        raise ValueError("Expected a stable version")
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
    local = [p["version"] for p in lock["package"]
             if p["name"] == "bear-torrent"]
    if local != [version]:
        raise ValueError("Cargo.lock must match the release version")
    expected = set(packages(version)) | SUMS
    notes = ROOT / "integration/release-notes.md"
    check_links(notes.read_text(encoding="utf-8"), version, expected)
    if assets is not None:
        names = {p.name for p in assets.iterdir() if p.is_file()}
        if names != expected:
            raise ValueError(f"Release assets differ: {names ^ expected}")
        script = ROOT / "packaging/manifest.sh"
        subprocess.run(["bash", script, "verify", version, assets],
                       check=True)
    return version


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--assets", type=Path)
    print(check(parser.parse_args().assets))
