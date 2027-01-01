"""Exercise the release signer with a temporary, unrelated identity."""

import base64
import os
from pathlib import Path
import shutil
import subprocess as sp
import tempfile
import unittest

import release

ROOT = Path(__file__).resolve().parents[1]
SCRIPT = ROOT / "packaging" / "manifest.sh"
APP = "bear-torrent"


def openssl(*args, data=None):
    return sp.check_output(["openssl", *args], input=data, stderr=sp.PIPE)


def public_key(certificate):
    pem = openssl("x509", "-inform", "DER", "-in", certificate,
                  "-pubkey", "-noout")
    return openssl("rsa", "-RSAPublicKey_out", "-pubin", "-outform", "DER",
                   data=pem)


class Manifest(unittest.TestCase):
    def test_compiled_pin_matches_the_signer(self):
        pin = SCRIPT.with_name("Bear-Windows.cer")
        key = SCRIPT.with_name("Bear-Update.der")
        self.assertEqual(public_key(pin), key.read_bytes())

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.work = Path(temp.name)
        self.out = self.work / "out"
        self.out.mkdir()
        self.script = shutil.copy(SCRIPT, self.work)
        for arch in ("x64", "arm64"):
            for suffix in ("-setup.exe", ".zip"):
                self.add(f"windows-{arch}{suffix}")
            for suffix in ("deb", "rpm", "tar.gz"):
                self.add(f"linux-{arch}.{suffix}")
        self.last = self.add("macos.dmg")

    def add(self, suffix):
        file = self.out / f"{APP}-1.2.3-{suffix}"
        file.write_text(file.name)
        return file

    def signing_env(self):
        key = self.work / "test.pem"
        leaf = self.work / "Bear-Windows.cer"
        openssl("req", "-newkey", "rsa:2048", "-nodes", "-x509", "-days",
                "1", "-subj", "/CN=Test", "-keyout", key, "-outform",
                "DER", "-out", leaf)
        (self.work / "Bear-Update.der").write_bytes(public_key(leaf))
        pem = openssl("x509", "-inform", "DER", "-in", leaf)
        pfx = openssl("pkcs12", "-export", "-inkey", key, "-passout",
                      "pass:test", data=pem)
        return dict(WINDOWS_CERTIFICATE=base64.b64encode(pfx).decode(),
                    WINDOWS_CERTIFICATE_PASSWORD="test")

    def check(self, mode, success, **env):
        result = sp.run(
            ["bash", self.script, mode, "1.2.3", self.out],
            env={"PATH": os.environ["PATH"], "TMPDIR": str(self.work), **env},
            capture_output=True,
        )
        self.assertEqual(result.returncode == 0, success, result.stderr)
        self.assertEqual(list(self.work.glob("tmp.*")), [])

    def test_sign_verify_and_refuse_changes(self):
        self.check("sign", False)
        env = self.signing_env()
        self.check("sign", True, **env)
        self.check("verify", True)
        self.assertEqual(len(list(self.out.iterdir())), 13)
        sig = self.out / "SHA256SUMS.sig"
        original = sig.read_bytes()
        sig.write_bytes(original[1:])
        self.check("verify", False)
        sig.write_bytes(original)
        self.last.write_bytes(b"changed")
        self.check("verify", False)
        self.last.unlink()
        self.check("sign", False, **env)
        self.add("macos.dmg")
        shutil.copy(SCRIPT.with_name("Bear-Windows.cer"), self.work)
        self.check("sign", False, **env)
        self.check("verify", False)


class ReleaseChecks(unittest.TestCase):
    def test_version_and_links(self):
        version = release.check()
        names = set(release.packages(version)) | release.SUMS
        notes = ROOT / "integration/release-notes.md"
        text = notes.read_text(encoding="utf-8")
        for old, new in (("SHA256SUMS.sig", "SHA256SUMS"),
                         ("windows-x64", "windows-arm64"),
                         ("[mac]:", "[other]:")):
            with self.subTest(old=old), self.assertRaises(ValueError):
                release.check_links(text.replace(old, new), version, names)

    def test_publish_requires_the_signed_assets(self):
        with tempfile.TemporaryDirectory() as directory:
            with self.assertRaises(ValueError):
                release.check(Path(directory))
        workflow = ROOT / ".github/workflows/release.yml"
        text = workflow.read_text()
        self.assertIn('manifest.sh sign "$VERSION" packages', text)
        publish = text.partition("\n  publish:")[2]
        self.assertIn("signed-checksums", publish)
        self.assertIn("SHA256SUMS SHA256SUMS.sig", publish)
        self.assertLess(publish.index("manifest.sh verify"),
                        publish.index("gh release create"))


if __name__ == "__main__":
    unittest.main()
