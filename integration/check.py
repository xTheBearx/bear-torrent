#!/usr/bin/env python3
"""Run the same checks locally from any directory. Requires Python 3.11+."""

import argparse
import os
import subprocess
import sys

from vendor import ROOT, verify


def commands(platform, libraries):
    yield [sys.executable, "integration/test_checks.py"]
    yield ["cargo", "fmt", "--check", "-p", "bear-torrent"]
    yield ["cargo", "clippy", "--locked", "--all-targets", "--", "-D", "warnings"]
    yield ["cargo", "test", "--locked"]
    if libraries:
        packages = [arg for name in libraries for arg in ("-p", name)]
        yield ["cargo", "test", "--locked", "--lib", *packages]
    if platform == "linux":
        yield ["bash", "integration/test-linux.sh"]
    elif platform == "win32":
        yield ["pwsh", "-NoProfile", "-File", "integration/test-windows-package.ps1"]
    # On macOS, cargo test already includes the AppKit launch test.


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--offline", action="store_true", help="Use only cached Cargo dependencies")
    args = parser.parse_args()
    if args.offline:
        os.environ["CARGO_NET_OFFLINE"] = "true"
    print("Checking vendor inventory", flush=True)
    libraries = verify(ROOT)
    for command in commands(sys.platform, libraries):
        print("+", *command, flush=True)
        subprocess.run(command, cwd=ROOT, check=True)
    print("Local checks passed.")


if __name__ == "__main__":
    try:
        main()
    except (OSError, ValueError, KeyError, subprocess.CalledProcessError) as error:
        sys.exit(f"Local checks failed. {error}")
