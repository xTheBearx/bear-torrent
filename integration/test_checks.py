"""Offline tests for local checks, vendor patches and dependency reports."""

import io
import json
import runpy
import shutil
import sys
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

from check import commands

from vendor import ROOT, compare, fingerprint, read, verify


class VendorTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.crate = self.root / "vendor/test-crate"
        self.crate.mkdir(parents=True)
        self.manifest = self.crate / "Cargo.toml"
        self.manifest.write_text(
            '[package]\nname = "test-crate"\n'
            'version = "1.2.3"\nrepository = "example"\n'
        )
        (self.crate / "lib.rs").write_bytes(b"// Test\n")
        (self.crate / "fixture.bin").write_bytes(b"\n")
        (self.root / "Cargo.toml").write_text(
            '[patch.crates-io]\ntest-crate = { path = "vendor/test-crate" }\n'
        )
        (self.root / "Cargo.lock").write_text(
            '[[package]]\nname = "test-crate"\nversion = "1.2.3"\n'
        )
        (self.root / "integration").mkdir()
        (self.root / "integration/vendor.toml").write_text(
            '[test-crate]\nversion = "1.2.3"\n'
            'repository = "example"\nlibrary_tests = true\n'
            f'published_sha256 = "{fingerprint(self.crate, published=True)}"\n'
            f'sha256 = "{fingerprint(self.crate)}"\n'
        )

    def test_checkout_line_endings_are_ignored_only_for_text(self):
        (self.crate / "lib.rs").write_bytes(b"// Test\r\n")
        self.assertEqual(verify(self.root), ["test-crate"])
        (self.crate / "fixture.bin").write_bytes(b"\r\n")
        with self.assertRaisesRegex(ValueError, "test-crate changed"):
            verify(self.root)

    def test_edit_or_rename_changes_the_fingerprint(self):
        path = self.crate / "lib.rs"
        path.write_bytes(b"// Different\n")
        with self.assertRaisesRegex(ValueError, "test-crate changed"):
            verify(self.root)
        path.write_bytes(b"// Test\n")
        path.rename(self.crate / "new.rs")
        with self.assertRaisesRegex(ValueError, "test-crate changed"):
            verify(self.root)

    def test_unlisted_crate_or_missing_override(self):
        (self.crate.parent / "extra").mkdir()
        with self.assertRaisesRegex(ValueError, "extra"):
            verify(self.root)
        (self.crate.parent / "extra").rmdir()
        (self.root / "Cargo.toml").write_text("[patch.crates-io]\n")
        with self.assertRaisesRegex(ValueError, "patches"):
            verify(self.root)

    def test_manifest_version_or_repository_changed(self):
        original = self.manifest.read_text()
        for key in ("1.2.3", "example", "test-crate"):
            with self.subTest(key=key):
                self.manifest.write_text(original.replace(key, "other"))
                with self.assertRaisesRegex(ValueError, "upstream"):
                    verify(self.root)

    def test_override_must_point_to_inventory_folder(self):
        manifest = self.root / "Cargo.toml"
        manifest.write_text(manifest.read_text().replace("vendor/", "local/"))
        with self.assertRaisesRegex(ValueError, "use vendor/test-crate"):
            verify(self.root)

    def test_lockfile_selects_a_registry_copy_alongside_the_patch(self):
        lock = self.root / "Cargo.lock"
        lock.write_text(lock.read_text() * 2 + 'source = "registry+example"\n')
        with self.assertRaisesRegex(ValueError, "Cargo.lock"):
            verify(self.root)

    def test_diff_rejects_wrong_source_even_at_the_same_version(self):
        baseline = self.root / "upstream"
        shutil.copytree(self.crate, baseline)
        (baseline / ".cargo-ok").write_text("marker")
        self.assertEqual(
            fingerprint(baseline, published=True), fingerprint(self.crate)
        )
        (baseline / "lib.rs").write_bytes(b"// Modified")
        with self.assertRaisesRegex(ValueError, "published"):
            compare(self.root, baseline, False)

    def test_diff_checks_baseline_and_distinguishes_a_diff_from_a_git_error(
        self,
    ):
        baseline = self.root / "original source"
        shutil.copytree(self.crate, baseline)
        with patch("vendor.subprocess.run") as run:
            run.return_value.returncode = 1
            compare(self.root, baseline, True)
            self.assertIn("--stat", run.call_args.args[0])
            run.return_value.check_returncode.assert_not_called()
            run.return_value.returncode = 128
            compare(self.root, baseline, False)
            run.return_value.check_returncode.assert_called_once()
        (baseline / "Cargo.toml").write_text(
            '[package]\nname="test-crate"\nversion="1.0"'
        )
        with self.assertRaisesRegex(ValueError, "unpacked"):
            compare(self.root, baseline, True)


class LockedPatchTests(unittest.TestCase):
    """Check dependency substitutions without building vendor tools."""

    @classmethod
    def setUpClass(cls):
        cls.packages = read(ROOT / "Cargo.lock")["package"]
        cls.local = {
            p["name"]: p["dependencies"]
            for p in cls.packages
            if "source" not in p
        }

    def test_dht_uses_no_direct_chrono_dependency(self):
        # Other crates may still legitimately pull in chrono.
        self.assertNotIn(
            "chrono", {dep.split()[0] for dep in self.local["librqbit-dht"]}
        )

    def test_utp_resolves_a_compatible_ring_buffer(self):
        # Cargo adds the version when multiple versions are locked.
        links = [
            dep.split()
            for dep in self.local["librqbit-utp"]
            if dep.split()[0] == "ringbuf"
        ]
        self.assertEqual(len(links), 1)
        link = links[0]
        versions = [
            p["version"]
            for p in self.packages
            if p["name"] == "ringbuf"
            and (len(link) == 1 or p["version"] == link[1])
        ]
        self.assertEqual(len(versions), 1)
        self.assertRegex(versions[0], r"^0\.5\.[0-9]+$")
        self.assertGreaterEqual(int(versions[0].split(".")[2]), 2)


class LocalCheckTests(unittest.TestCase):
    def test_design_check_uses_the_selected_checkout_and_all_parsers(self):
        design = Path("my projects/bear-design")
        plan = list(commands("linux", [], design))
        checker = design / "tools" / "check_standard.py"
        self.assertEqual(
            plan[0],
            [
                sys.executable,
                str(checker),
                ".",
                "--parsers",
                "--fail-on",
                "advisory",
            ],
        )
        self.assertEqual(plan[1:], list(commands("linux", [])))

    def test_tests_are_locked_and_include_every_selected_library(self):
        plan = list(commands("darwin", ["one", "two"]))
        self.assertIn(["cargo", "test", "--locked"], plan)
        self.assertIn(
            ["cargo", "test", "--locked", "--lib", "-p", "one", "-p", "two"],
            plan,
        )
        self.assertIn(["cargo", "fmt", "--check", "-p", "bear-torrent"], plan)
        lint = "cargo clippy --locked --all-targets -- -D warnings"
        self.assertIn(lint.split(), plan)

    def test_desktop_checks_follow_the_host(self):
        self.assertIn(
            [sys.executable, "integration/test_windows_signing.py"],
            list(commands("linux", [])),
        )
        self.assertEqual(
            list(commands("linux", []))[-1],
            ["bash", "integration/test-linux.sh"],
        )
        self.assertEqual(
            list(commands("win32", []))[-1][-1],
            "integration/test-windows-package.ps1",
        )
        self.assertEqual(
            list(commands("darwin", []))[-1], ["cargo", "test", "--locked"]
        )


class DependencyTests(unittest.TestCase):
    script = ROOT / "integration/check-dependencies.py"

    def test_cargo_tree_keeps_distinct_versions_and_excludes_app(self):
        script = runpy.run_path(str(self.script))
        with patch("subprocess.run") as run, patch("sys.argv", ["check"]):
            run.return_value.stdout = (
                "bear-torrent v1.0.0 (/app)\n"
                "example v2.0.0 (/app/vendor/example)\n"
                "example v1.0.0\nexample v1.0.0 (*)\n"
            )
            self.assertEqual(
                script["libraries"](),
                [("example", "1.0.0"), ("example", "2.0.0")],
            )
            self.assertIn("--locked", run.call_args.args[0])

    def test_report_distinguishes_notices_from_errors(self):
        for info, kind, status in [(True, "notice", 0), (False, "error", 1)]:
            with self.subTest(kind=kind):
                affected = {
                    "package": {"name": "example"},
                    "database_specific": {"informational": info},
                    "ranges": [{"events": [{"fixed": "1.0.1"}]}],
                }
                entry = {"id": "TEST", "summary": "Example"}
                batch = {"results": [{"vulns": [entry]}]}
                report = {**entry, "affected": [affected]}
                replies = [
                    io.BytesIO(json.dumps(data).encode())
                    for data in (batch, report)
                ]
                output = io.StringIO()
                with (
                    patch("sys.argv", ["check", "example", "1.0.0"]),
                    patch("sys.stdout", output),
                    patch("urllib.request.urlopen", side_effect=replies),
                    self.assertRaises(SystemExit) as exit_status,
                ):
                    runpy.run_path(str(self.script), run_name="__main__")
                self.assertEqual(exit_status.exception.code, status)
                self.assertEqual(
                    output.getvalue(),
                    f"::{kind}::example 1.0.0: Example "
                    "(TEST, fixed in: 1.0.1)\n"
                    "Checked 1 libraries.\n",
                )


if __name__ == "__main__":
    unittest.main()
