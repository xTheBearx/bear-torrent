#!/usr/bin/env python3
"""Run the same checks locally from any directory. Requires Python 3.11+."""

import argparse
import os
import subprocess
import sys
from pathlib import Path

from vendor import CHECK_ERRORS, ROOT, verify


def commands(platform, libraries, bear_design=None):
    if bear_design is not None:
        checker = bear_design / "tools" / "check_standard.py"
        yield [
            sys.executable,
            str(checker),
            ".",
            "--parsers",
            "--fail-on",
            "advisory",
        ]
    yield [sys.executable, "integration/test_checks.py"]
    yield [sys.executable, "integration/release.py"]
    yield [sys.executable, "integration/code_map.py", "--check"]
    yield [sys.executable, "integration/third_party.py", "--check"]
    yield ["cargo", "fmt", "--check", "-p", "bear-torrent"]
    yield [
        "cargo",
        "clippy",
        "--locked",
        "--all-targets",
        "--",
        "-D",
        "warnings",
    ]
    yield ["cargo", "test", "--locked"]
    if libraries:
        packages = [arg for name in libraries for arg in ("-p", name)]
        yield ["cargo", "test", "--locked", "--lib", *packages]
    yield from desktop_commands(platform)


def desktop_commands(platform):
    """Test the desktop integration available on the host."""
    if platform == "linux":
        yield [sys.executable, "integration/test_windows_signing.py"]
        yield [sys.executable, "integration/test_manifest.py"]
        yield ["bash", "integration/test-linux.sh"]
    elif platform == "win32":
        yield [
            "pwsh",
            "-NoProfile",
            "-File",
            "integration/test-windows-package.ps1",
        ]
    # On macOS, cargo test already includes the AppKit launch test.


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--offline",
        action="store_true",
        help="Use only cached Cargo dependencies",
    )
    parser.add_argument(
        "--bear-design",
        type=Path,
        help="Fail on any Bear source finding using this trusted checkout",
    )
    args = parser.parse_args()
    design = args.bear_design.resolve() if args.bear_design else None
    if args.offline:
        os.environ["CARGO_NET_OFFLINE"] = "true"
    print("Checking vendor inventory", flush=True)
    libraries = verify(ROOT)
    for command in commands(sys.platform, libraries, design):
        print("+", *command, flush=True)
        subprocess.run(command, cwd=ROOT, check=True)
    print("Local checks passed.")


if __name__ == "__main__":
    try:
        main()
    except CHECK_ERRORS as error:
        sys.exit(f"Local checks failed. {error}")
