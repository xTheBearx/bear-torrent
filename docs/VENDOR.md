# Maintaining the desktop and torrent engine patches

Bear Torrent uses local Cargo overrides for eight published crates. Prefer removing an
override once the upstream version provides the behavior that the application needs.
Until then, keep each change small, identify it with a `Bear Torrent patch` comment and
test it from the application where possible. Application tests survive removal of a fork.

[Cargo.toml](../Cargo.toml) selects the overrides. The
[inventory](../integration/vendor.toml) records the package version, upstream repository,
fingerprints and whether we run the crate's library tests in the locked build. The
`sha256` field describes the local copy. The `published_sha256` field describes the
unpacked crate obtained through Cargo, excluding its generated `.cargo-ok` marker.
These are fingerprints of file trees. Use Cargo to verify downloaded archives against
the registry before recording a new baseline.

## What to keep and when to remove it

The published crates identify their source revisions in `.cargo_vcs_info.json`.
The five 9.1.0 crates share [rqbit 4309d38](https://github.com/ikatson/rqbit/tree/4309d38769ef93f6ee4f01a1ab147009a197fa8f).
Two more engine crates use [dualstack-sockets e2f221c](https://github.com/ikatson/librqbit-dualstack-sockets/tree/e2f221ca745c25c7790abb593ed260ce5a499fa1)
and [µTP c26f57b](https://github.com/ikatson/librqbit-utp/tree/c26f57b2debbe35ed0ace1ad419de529f7a5bf95).
Review the core, peer protocol and engine together when updating BitTorrent v2 support.

The desktop uses [eframe 0.38.1](https://github.com/emilk/egui/tree/4c9460b644b27168d16fdadf646f4390aab2250f/crates/eframe).
Keep the published manifest, sources, icon and README with the upstream
[MIT notice](../vendor/eframe/LICENSE). Cargo's local extraction marker,
VCS metadata, original workspace manifest and standalone lockfile are omitted.
Review changes in `epi.rs` and `src/native/` alongside the identical patch in
Bear PDF. The locked application tests exercise the presentation decision
directly without eframe's own development dependencies.

The patches are maintained locally. For upstream contributions, first separate the
small µTP dependency change and the DHT timestamp change from application-specific
removals. Send each independently with a test and track its upstream disposition.
For v2, coordinate the protocol, metadata and engine changes before retiring any of
those overrides. Keep the existing behavior tested throughout the transition.

| Published crate | Local changes | Verification and retirement criteria |
| --- | --- | --- |
| [eframe 0.38.1](https://crates.io/crates/eframe/0.38.1) | Skips redundant Glow presentations during passive pointer movement. | Run `cargo test --locked --test presentation`, the row interaction tests and the CPU and redraw checks in the developer guide. Remove the override and opt-in when upstream skips identical frames and preserves native window recovery. |
| [librqbit 9.1.0](https://crates.io/crates/librqbit/9.1.0) | Adds v2 metadata exchange, piece verification and seeding. Omits unused services and their dependencies. Writes downloaded blocks without handing over the worker while the disk answers quickly, checks finished pieces while more blocks arrive, and requests more blocks at once from a fast peer. | Run the app's `v2_torrents_are_downloaded_repaired_and_shared`, `hybrid_torrents_are_used_as_v1` and `loopback_transfer` tests. Run `cargo test --locked --test disk_pace` for the write path and `cargo test --locked --test request_window` for the number of requests. Remove when upstream supports these paths, optional services can stay disabled and writing a block costs no hand-over. |
| [librqbit-core 9.1.0](https://crates.io/crates/librqbit-core/9.1.0) | Checks torrent lengths and IDs and reads v2 file trees, piece layers and padding. | Run the library tests and the app's v2 and hybrid fixtures. Retire when upstream preserves checked sizes, rejects invalid metadata and reports the same file boundaries and lengths. |
| [librqbit-peer-protocol 9.1.0](https://crates.io/crates/librqbit-peer-protocol/9.1.0) | Adds BEP 52 messages and allows their headers and payloads to fit in the read buffer. | Run `test_hash_messages` and the app's `v2_piece_hashes_come_in_parts`. Retire when the upstream codec and buffer support the full message range. |
| [librqbit-tracker-comms 9.1.0](https://crates.io/crates/librqbit-tracker-comms/9.1.0) | Bounds tracker requests, addresses, redirects, replies and intervals. Ignores proxy settings. Honors the chosen interface and falls back to IPv4. | Run the library tests including `replies_and_redirects_are_limited`. Check the chosen adapter and IPv4-only operation on a host with those configurations. Remove only when upstream preserves both the limits and the routing behavior. |
| [librqbit-dht 9.1.0](https://crates.io/crates/librqbit-dht/9.1.0) | Stores peer timestamps with `std::time::SystemTime`. | Inspect `cargo tree --locked -p librqbit-dht --depth 1` and check peer-store serialization in the candidate. Retire when the library no longer needs a separate time dependency for this field. Other packages can still depend on `chrono`. |
| [librqbit-dualstack-sockets 0.7.0](https://crates.io/crates/librqbit-dualstack-sockets/0.7.0) | Binds Windows sockets to the chosen adapter and its address. | The app tests the missing-adapter and restart paths. Verify the local socket addresses on Windows with two adapters, including a disconnect and reconnect. Retire when upstream binds both outgoing and listening sockets correctly. |
| [librqbit-utp 0.7.0](https://crates.io/crates/librqbit-utp/0.7.0) | Requires `ringbuf` 0.5.2 or later in the 0.5 series and updates a deprecated constant. | Check `cargo tree --locked -p librqbit-utp --depth 1` and run the candidate's µTP tests. Retire when upstream resolves a compatible fixed dependency and the app can build and transfer with that version. |

## Local checks

Run these commands from the repository root with Python 3.11 or later.

```sh
python3 integration/vendor.py
python3 integration/check.py
```

The first command works offline without Cargo. It compares the inventory with the
override paths, directories, crate manifests and lockfile. It rejects a second registry
copy of a patched package. It also checks the relative names and contents of every
vendored file. Text sources use normalized line endings for Windows checkouts.
Binary fixtures are compared byte for byte. Keep build output outside `vendor/`.

The second command includes the first check, Python regressions, formatting, Clippy,
the locked application tests, selected library tests and the host desktop checks. Use
`--offline` if Cargo's dependencies are already cached. See
[the developer guide](../DEVELOPMENT.md) for the platform requirements.

The build compiles all eight overrides. The locked library test list covers core,
peer protocol and tracker communications. The Python regressions also check the
resolved µTP ring buffer and the absence of a direct DHT dependency on `chrono`.
Keep the existing dependency check separate since it needs a network.

### Testing the remaining libraries

Cargo refuses `cargo test --locked -p NAME --lib` for `librqbit`, `librqbit-dht`,
`librqbit-dualstack-sockets` and `librqbit-utp` because these dependencies have
their own development dependencies and are outside the application workspace.
Application tests use loopback transfers with DHT disabled. They cannot confirm
DHT behavior, µTP interoperability or Windows adapter binding on their own.

To exercise a candidate directly, use a disposable checkout of its upstream workspace
at the matching release. Follow that project's toolchain and test prerequisites.
Apply the changes under review and include any companion overrides in the temporary
workspace. For example, the v2 engine needs the corresponding core and peer protocol.
Confirm the selected paths with `cargo tree`, then run `cargo test -p NAME --lib`
in that checkout. The µTP suite also needs its reference implementation and development
dependencies. Some socket tests need multicast, IPv6 or a specific adapter on the host.
Keep any additional dependencies, generated lockfiles and build artifacts out of
`vendor/`. Record the host, tests and skips in the upgrade review.

## Upgrade one patch set

1. Start with a clean checkout and a passing local check. Locate an unpacked copy of
   the original published crate at the exact package version in the inventory. Use
   a trusted crate archive or an unmodified Cargo registry source directory.
   For example, run `cargo info --registry crates-io librqbit-core@9.1.0` outside
   the checkout and look under `$CARGO_HOME/registry/src/` (default `~/.cargo/registry/src/`).
2. Compare the upstream tree against the local copy. The following example prints a
   summary and then the full diff. Both commands verify the unpacked tree against
   the published fingerprint before running Git locally. Review removed files
   too. Generated Cargo metadata, examples and package manifests may differ.

   ```sh
   python3 integration/vendor.py diff /path/to/librqbit-core-9.1.0 --stat
   python3 integration/vendor.py diff /path/to/librqbit-core-9.1.0
   ```

3. Compare the published base with the candidate release. Try removing the override
   first. If some behavior is still missing, start from the new release and reapply
   only the required changes. Preserve licenses. Move any essential regression from
   a retiring copy into the application tests.
4. Update the root manifest and lockfile together. Inspect `cargo tree --locked -d`
   and the selected crate versions. Update this table, the inventory and any explicit
   package names in the release workflow. Remove the local directory and inventory
   entry for each retired override. Update the matching dependency assertions in
   [test_checks.py](../integration/test_checks.py) when retiring a dependency patch.
5. Review `git diff -- vendor` and `git status --short vendor`. For deliberate changes,
   run `python3 integration/vendor.py fingerprints` and copy only the reviewed values
   into the inventory. On a version change, use `python3 integration/vendor.py fingerprints --published PATH`
   for the new upstream tree, and update the source revision above. Both commands only
   print hashes.
6. Run the full local checks and the platform checks in the table. Record upstream
   issue or pull request links here when available so the next upgrade can revisit them.
