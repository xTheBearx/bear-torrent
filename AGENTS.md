# Working on Bear Torrent

Bear Torrent is a BitTorrent app for Windows, Linux and macOS. Keep these
behaviours: nothing is written before the user approves the file list, only the
chosen network is used, harmful links and paths are refused, and logs hold no
names, paths or addresses.

- Follow the [Bear coding standard](https://github.com/xTheBearx/bear-design/blob/main/CODING.md).
- Use the [Bear code quality standard](https://github.com/xTheBearx/bear-design/blob/main/CODE_QUALITY.md) for source and tests.
- Before editing the user interface, read the [Bear design guide](https://github.com/xTheBearx/bear-design/blob/main/DESIGN.md).
- Lay out the repository and its README as [GITHUB.md](https://github.com/xTheBearx/bear-design/blob/main/GITHUB.md) says.
- Read the [code map](docs/CODE-MAP.md) first, then [DEVELOPMENT.md](DEVELOPMENT.md)
  for setup, supported platforms and releases.

## Where changes belong

| Path | Responsibility | Entry point or source of truth |
|---|---|---|
| `src/transfer/` | Review, download and resume of one torrent | `src/transfer.rs` |
| `src/window/`, `src/downloads/` | The user interface | `src/window/commands.rs` |
| `docs/HELP.md` | The help shown in the app | `src/help.rs` |
| `vendor/` | Patched libraries | `docs/VENDOR.md`, `integration/vendor.toml` |
| `THIRD-PARTY.txt` | Generated licences | `integration/third_party.py` |
| `docs/CODE-MAP.md` | Where the code for each task is | `integration/code_map.py` |
| `integration/`, `packaging/` | Checks, installers and releases | `integration/check.py` |

## Commands

Run from the repository root with a stable Rust toolchain and Python 3.11 or
later. [DEVELOPMENT.md](DEVELOPMENT.md#local-checks) lists the system tools.

| Check | Command |
|---|---|
| Run one test | `cargo test --locked loopback_transfer` |
| Regenerate the code map | `python3 integration/code_map.py` |
| Regenerate the licences | `python3 integration/third_party.py` |
| Full local check | `python3 integration/check.py --bear-design ../bear-design` |

The full local check with `--bear-design` is the gate. Continuous integration
runs the same script without it, because the checker is in a private
repository. Windows and macOS are built and tested by the release workflow.

## Working in parallel

Keep one current plan in the task or issue. Record the base commit, owner and
paths before editing. Each file has one active writer. In a shared checkout the
integrator stages and commits, regenerates the code map and licences after
merging and runs the full check.

## Finishing

Update the README, `docs/HELP.md` or `DEVELOPMENT.md` when behaviour or
commands change. Return the changed paths, the commands run with their results
and what is left.
