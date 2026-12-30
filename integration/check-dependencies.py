#!/usr/bin/env python3
"""Look for known security problems in the libraries Bear Torrent uses.

Ask https://osv.dev about libraries built on any platform, including local
patches in vendor/. OSV includes the Rust security database. Security problems
fail the check. Libraries that are only unmaintained are listed as notes.
"""

import json
import subprocess
import sys
import urllib.request

# Problems that do not affect Bear Torrent: "id": "why".
ACCEPTED = {}


def ask(path, body=None):
    request = urllib.request.Request(
        "https://api.osv.dev/v1/" + path,
        data=json.dumps(body).encode() if body else None,
        headers={"Content-Type": "application/json"},
    )
    with urllib.request.urlopen(request, timeout=60) as reply:
        return json.load(reply)


def fixes(problem, name):
    """The versions that solve a problem."""
    found = []
    for affected in problem.get("affected", []):
        if affected["package"]["name"] == name:
            for span in affected.get("ranges", []):
                found += [e["fixed"] for e in span["events"] if "fixed" in e]
    return ", ".join(sorted(set(found))) or "none yet"


def libraries():
    """List distinct Cargo dependencies or a single requested version."""
    if len(sys.argv) > 1:
        return [(sys.argv[1], sys.argv[2])]
    command = (
        "cargo tree --locked --target all -e normal,build "
        "--prefix none --format {p}"
    )
    tree = subprocess.run(
        command.split(), check=True, capture_output=True, text=True
    ).stdout
    words = [line.split() for line in tree.splitlines() if line]
    return sorted(
        {(w[0], w[1].removeprefix("v")) for w in words}
        - {("bear-torrent", words[0][1][1:])}
    )


def query(used):
    queries = [
        {
            "version": version,
            "package": {"name": name, "ecosystem": "crates.io"},
        }
        for name, version in used
    ]
    reply = ask("querybatch", {"queries": queries})["results"]
    assert len(reply) == len(used), "incomplete reply"
    return reply


def report(problem, name, version, names):
    """Print the workflow annotation and return whether it is an error."""
    note = any(
        (a.get("database_specific") or {}).get("informational")
        for a in problem["affected"]
    )
    why = next((ACCEPTED[n] for n in names if n in ACCEPTED), None)
    kind = "notice" if note or why else "error"
    reason = f" Accepted: {why}" if why else ""
    print(
        f"::{kind}::{name} {version}: {problem.get('summary', '')} "
        f"({problem['id']}, fixed in: {fixes(problem, name)}){reason}"
    )
    return kind == "error"


def main():
    used = libraries()
    assert used, "no libraries found"
    reply = query(used)
    bad, seen = False, set()
    for (name, version), result in zip(used, reply):
        assert not result.get("next_page_token"), f"incomplete reply for {name}"
        for entry in result.get("vulns", []):
            problem = ask("vulns/" + entry["id"])
            names = {problem["id"], *problem.get("aliases", [])}
            if names & seen or problem.get("withdrawn"):
                continue
            seen |= names
            bad |= report(problem, name, version, names)
    print(f"Checked {len(used)} libraries.")
    return bad


if __name__ == "__main__":
    sys.exit(main())
