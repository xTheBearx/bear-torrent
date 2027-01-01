"""Exercise Windows release signing offline, using only a disposable PFX."""

import base64
import hashlib
import os
import shutil
import subprocess
import tempfile
import unittest
import zipfile
from pathlib import Path

PACKAGING = Path(__file__).resolve().parents[1] / "packaging"
PIN = PACKAGING / "Bear-Windows.cer"
SIGN = PACKAGING / "sign.sh"
EXPECTED = "160c2f72951de003913995f9ffca72054886be70d5067376bacdc0de1d62304a"
COMPILER = "x86_64-w64-mingw32-gcc"
TOOLS = ("openssl", "osslsigncode", COMPILER)
PASSWORD = "test only $?!"
# Require the timestamp option, then omit it to keep the test offline. The
# actual signing and verification commands both use the installed tool.
OFFLINE = """#!/usr/bin/env python3
import os
import subprocess
import sys
from pathlib import Path

args = sys.argv[1:]
if args[0] == "sign":
    assert "-readpass" in args and "-pass" not in args
    index = args.index("-ts")
    if "ATTEMPTS" in os.environ:
        with open(os.environ["ATTEMPTS"], "a") as log:
            print(args[index + 1], file=log)
        sys.exit(1)
    del args[index:index + 2]
subprocess.run([os.environ["SIGNER"], *args], check=True)
if args[0] == "verify" and "VERIFIED" in os.environ:
    with open(os.environ["VERIFIED"], "a") as log:
        print("verified", file=log)
if args[0] == "sign" and os.environ.get("CORRUPT"):
    path = Path(args[args.index("-out") + 1])
    data = bytearray(path.read_bytes())
    data[512] ^= 1
    path.write_bytes(data)
"""


def run_sign(script, target, **values):
    # Never inherit any release credentials from the calling environment.
    env = {"PATH": os.environ["PATH"], **values}
    return subprocess.run(
        ["bash", script, target], env=env, text=True, capture_output=True,
        check=False, timeout=30,
    )


class SigningPolicy(unittest.TestCase):
    @unittest.skipUnless(shutil.which("pwsh"), "requires PowerShell 7")
    def test_provisioning_offline(self):
        script = PACKAGING / "test-signing-key.ps1"
        subprocess.run(
            ["pwsh", "-NoProfile", "-NonInteractive", "-File", script],
            check=True, timeout=60,
        )

    def test_main_only_release_secrets(self):
        path = PACKAGING.parent / ".github/workflows/release.yml"
        workflow = path.read_text(encoding="utf-8")
        windows = workflow.split("\n  windows:\n", 1)[1].split(
            "\n  windows-test:\n", 1
        )[0]
        branch = "github.ref == 'refs/heads/main' && "
        self.assertIn("environment: ${{ " + branch + "'release' || '' }}",
                      windows)
        self.assertIn("WIN_SIGN_REQUIRED: ${{ " + branch + "'1' || '0' }}",
                      windows)
        for name in ("WINDOWS_CERTIFICATE", "WINDOWS_CERTIFICATE_PASSWORD"):
            line = name + ": ${{ " + branch + "secrets." + name + " || '' }}"
            self.assertIn(line, windows)
            self.assertEqual(workflow.count("secrets." + name + " "), 1)

    def test_shared_public_certificate(self):
        self.assertEqual(hashlib.sha256(PIN.read_bytes()).hexdigest(), EXPECTED)

    def test_unsigned_only_for_local_builds_with_neither_secret(self):
        with tempfile.TemporaryDirectory() as temp:
            target = Path(temp) / "example.exe"
            target.write_bytes(b"unchanged")
            unsigned = run_sign(SIGN, target)
            self.assertEqual(unsigned.returncode, 0, unsigned.stderr)
            for values in (
                {"WIN_SIGN_REQUIRED": "1"},
                {"WINDOWS_CERTIFICATE": "bad"},
                {"WINDOWS_CERTIFICATE_PASSWORD": PASSWORD},
                {"WINDOWS_CERTIFICATE": "invalid!",
                 "WINDOWS_CERTIFICATE_PASSWORD": PASSWORD},
            ):
                with self.subTest(keys=tuple(values)):
                    result = run_sign(SIGN, target, **values)
                    self.assertNotEqual(result.returncode, 0)
                    self.assertNotIn(PASSWORD, result.stderr + result.stdout)
                    self.assertEqual(target.read_bytes(), b"unchanged")


def generate_fixture(folder):
    def command(*args, data=""):
        subprocess.run(
            args, check=True, cwd=folder, text=True, input=data,
            capture_output=True, env={"PATH": os.environ["PATH"]},
        )

    command(COMPILER, "-x", "c", "-", "-o", "test.exe",
            data="int main(void) { return 0; }\n")
    command("openssl", "req", "-x509", "-newkey", "rsa:2048", "-nodes",
            "-days", "1", "-subj", "/CN=Offline signing test",
            "-addext", "extendedKeyUsage=codeSigning",
            "-addext", "keyUsage=digitalSignature",
            "-out", "test.pem", "-keyout", "key.pem")
    command("openssl", "pkcs12", "-export", "-inkey", "key.pem",
            "-in", "test.pem", "-out", "test.pfx",
            "-passout", "stdin", data=PASSWORD + "\n")
    command("openssl", "x509", "-in", "test.pem", "-outform", "DER",
            "-out", PIN.name)


@unittest.skipUnless(all(map(shutil.which, TOOLS)),
                     "requires OpenSSL, osslsigncode and MinGW-w64")
class SigningIntegration(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        temp = tempfile.TemporaryDirectory()
        cls.addClassCleanup(temp.cleanup)
        cls.folder = Path(temp.name)
        generate_fixture(cls.folder)
        cls.script = cls.folder / SIGN.name
        shutil.copyfile(SIGN, cls.script)
        wrapper = cls.folder / "osslsigncode"
        wrapper.write_text(OFFLINE, encoding="utf-8")
        wrapper.chmod(0o700)

    def setUp(self):
        self.target = self.folder / "unsigned program.exe"
        self.original = (self.folder / "test.exe").read_bytes()
        self.target.write_bytes(self.original)
        pfx = (self.folder / "test.pfx").read_bytes()
        self.values = dict(
            WIN_SIGN_REQUIRED="1",
            WINDOWS_CERTIFICATE=base64.b64encode(pfx).decode("ascii"),
            WINDOWS_CERTIFICATE_PASSWORD=PASSWORD,
            SIGNER=shutil.which("osslsigncode"),
            PATH=str(self.folder) + os.pathsep + os.environ["PATH"],
        )

    def test_valid_pfx_produces_verifiable_signature(self):
        result = run_sign(self.script, self.target, **self.values)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertNotEqual(self.original, self.target.read_bytes())
        subprocess.run(
            ["osslsigncode", "verify", "-CAfile", self.folder / "test.pem",
             "-in", self.target], check=True, capture_output=True,
        )

    def assert_rejected(self, script):
        result = run_sign(script, self.target, **self.values)
        self.assertNotEqual(result.returncode, 0)
        self.assertEqual(self.original, self.target.read_bytes())
        for name in ("WINDOWS_CERTIFICATE", "WINDOWS_CERTIFICATE_PASSWORD"):
            self.assertNotIn(self.values[name], result.stderr + result.stdout)

    def test_wrong_certificate(self):
        attempts = self.folder / "unexpected-signing"
        self.values["ATTEMPTS"] = str(attempts)
        self.assert_rejected(SIGN)
        self.assertFalse(attempts.exists())

    def test_no_unsigned_fallback_when_timestamps_fail(self):
        attempts = self.folder / "failed-timestamps"
        self.values["ATTEMPTS"] = str(attempts)
        self.assert_rejected(self.script)
        servers = attempts.read_text().splitlines()
        self.assertGreater(len(set(servers)), 1)

    def test_wrong_password(self):
        self.values["WINDOWS_CERTIFICATE_PASSWORD"] = "incorrect"
        self.assert_rejected(self.script)

    def test_damaged_signature_does_not_replace_input(self):
        self.values["CORRUPT"] = "1"
        self.assert_rejected(self.script)

    def build_installer(self, output):
        staging = output / "staging"
        files = staging / "packaging"
        files.mkdir(parents=True)
        for name in ("windows.sh", "windows.nsi", "sign.sh",
                     "bear-torrent.ico", "bear-torrent.png", "setup.bmp"):
            shutil.copyfile(PACKAGING / name, files / name)
        shutil.copyfile(self.folder / PIN.name, files / PIN.name)
        for name in ("assets", "integration", "README.md", "LICENSE",
                     "THIRD-PARTY.txt"):
            (staging / name).symlink_to(PACKAGING.parent / name)
        env = dict(self.values, VERIFIED=str(output / "verified"))
        if "NSISDIR" in os.environ:
            env["NSISDIR"] = os.environ["NSISDIR"]
        result = subprocess.run(
            ["bash", "packaging/windows.sh", "1.0.0", self.target,
             "x64", output], cwd=staging, env=env, text=True,
            capture_output=True, check=False, timeout=60,
        )
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)

    @unittest.skipUnless(shutil.which("makensis") and shutil.which("zip"),
                         "requires NSIS and zip")
    def test_portable_app_uninstaller_and_setup_are_signed(self):
        with tempfile.TemporaryDirectory() as temp:
            folder = Path(temp)
            self.build_installer(folder)
            count = (folder / "verified").read_text().splitlines()
            self.assertEqual(len(count), 3)
            with zipfile.ZipFile(next(folder.glob("*.zip"))) as archive:
                program, = [p for p in archive.namelist() if p.endswith(".exe")]
                self.target.write_bytes(archive.read(program))
            for file in (self.target, next(folder.glob("*-setup.exe"))):
                subprocess.run(
                    ["osslsigncode", "verify", "-CAfile",
                     self.folder / "test.pem", "-in", file],
                    check=True, capture_output=True,
                )


class UpgradeChecks(unittest.TestCase):
    integration = PACKAGING.parent / "integration"

    def test_stage_verify_then_commit(self):
        source = (PACKAGING / "windows.nsi").read_text()
        body = source.split('Section "Install"', 1)[1].split("SectionEnd")[0]
        steps = [
            "Call Recover",
            'SetOutPath "$stage"',
            'WriteUninstaller "$stage\\uninstall.exe"',
            "Call CheckProgram",
            "!insertmacro Payload Backup",
            'FileOpen $0 "$stage\\pending" w',
            "!insertmacro Payload Replace",
            'Delete "$stage\\pending"',
            "CreateShortcut",
            "Exec ",
        ]
        offsets = [body.index(step) for step in steps]
        self.assertEqual(offsets, sorted(offsets))
        self.assertNotIn("DeleteProgram", body)
        self.assertNotIn('Delete "$INSTDIR', body)
        self.assertIn("!insertmacro Payload Restore", source)
        self.assertIn("kernel32::MoveFileExW", source)
        self.assertIn('StrCmp $5 "${BINARY_SHA256}"', source)
        script = (PACKAGING / "windows.sh").read_text()
        self.assertLess(script.index("bash packaging/sign.sh"),
                        script.index("digest=$(sha256sum"))
        self.assertIn('"-DBINARY_SHA256=$digest"', script)

    def test_native_upgrade_gates(self):
        workflow = PACKAGING.parent / ".github/workflows/release.yml"
        release = workflow.read_text().split("\n  publish:")[0]
        self.assertIn("integration/test-windows-upgrade.ps1", release)
        self.assertIn("integration/test-linux-upgrade.sh", release)
        self.assertIn("install_bundle out/*.dmg", release)
        self.assertIn("windows-11-arm", release)
        upgrade = (self.integration / "test-windows-upgrade.ps1").read_text()
        for required in (
            "Test-Rollback", "Assert-Preserved", "'/S /UPDATE'",
            "Assert-Signed $setup", "Assert-Signed $exe",
            "Assert-Signed $remove", "TimeStamperCertificate",
            "GetCertHashString", "Get-PortableHash", "Win32_ProcessStartTrace",
            "Uninstall-App", "$digests[$Arch]",
        ):
            self.assertIn(required, upgrade)

    @unittest.skipUnless(shutil.which("pwsh"), "requires PowerShell")
    def test_upgrade_refuses_non_disposable_hosts(self):
        result = subprocess.run(
            ["pwsh", "-NoProfile", "-File",
             self.integration / "test-windows-upgrade.ps1",
             "-Arch", "x64", "-Version", "1.0.0"],
            text=True, capture_output=True, timeout=30, check=False,
            env=dict(os.environ, RUNNER_ENVIRONMENT="self-hosted"),
        )
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("hosted Windows runner", result.stderr)

    def test_modified_native_fixtures_are_rejected(self):
        with tempfile.TemporaryDirectory() as folder:
            fake = Path(folder) / "curl"
            fake.write_text(
                "#!/bin/sh\n"
                'while test "$1" != -o; do shift; done\n'
                'echo "modified" > "$2"\n'
            )
            fake.chmod(0o755)
            env = dict(os.environ, PATH=f"{folder}:{os.environ['PATH']}")
            for platform in ("linux-x64", "linux-arm64", "macos"):
                result = subprocess.run(
                    ["bash", self.integration / "previous-release.sh",
                     platform, folder], env=env, text=True, check=False,
                    capture_output=True, timeout=10,
                )
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("Unexpected SHA-256", result.stderr)
                self.assertFalse((Path(folder) / "version").exists())


if __name__ == "__main__":
    unittest.main()
