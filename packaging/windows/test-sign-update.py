"""Regression checks for the Windows update manifest using temporary keys only."""
from pathlib import Path
import runpy
import tempfile
import unittest
import zipfile

from cryptography.exceptions import InvalidSignature


class UpdateSigningTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.folder = Path(temp.name)
        self.msi = self.folder / "rustifly-v2.0.1-x86_64-pc-windows-msvc.msi"
        self.msi.write_bytes(b"fixture")
        self.portable()
        module = runpy.run_path(str(Path(__file__).with_name("sign-update.py")))
        self.sign = module["sign"]
        self.verify = module["verify"]
        self.pin = self.folder / "public.hex"
        self.sign.__globals__.update(STORE=self.folder / "fixture.dpapi", PIN=self.pin)
        module["initialize"](self.pin)
        self.sign(self.folder)

    def portable(self, flat=False):
        prefix = "" if flat else self.msi.stem + "/"
        with zipfile.ZipFile(self.msi.with_suffix(".zip"), "w") as archive:
            for name in ("rustifly.exe", "LICENSE", "THIRD-PARTY-NOTICES.txt",
                         "Getting started.txt", "rustifly-portable.txt"):
                archive.writestr(prefix + name, b"fixture")

    def test_correct_signature_and_changed_manifest(self):
        self.verify(self.folder)
        self.assertEqual(64, (self.folder / "checksums.txt.sig").stat().st_size)
        manifest = self.folder / "checksums.txt"
        manifest.write_bytes(manifest.read_bytes().replace(b"\n", b"\r\n"))
        with self.assertRaises(InvalidSignature):
            self.verify(self.folder)

    def test_reject_modified_installer(self):
        self.msi.write_bytes(b"changed")
        with self.assertRaisesRegex(SystemExit, "do not match"):
            self.verify(self.folder)

    def test_reject_flat_zip(self):
        self.portable(flat=True)
        with self.assertRaisesRegex(SystemExit, "portable payload"):
            self.sign(self.folder)

    def test_reject_unrelated_key(self):
        self.pin.write_text("00" * 32, encoding="ascii")
        with self.assertRaisesRegex(SystemExit, "does not match"):
            self.sign(self.folder)


if __name__ == "__main__":
    unittest.main()
