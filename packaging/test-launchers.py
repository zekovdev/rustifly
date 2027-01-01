"""Exercise native and Flatpak launcher installs using a release payload.

Uses the actual AUR package() and Flatpak install commands, without compiling or
launching the app. Ruby provides the existing YAML parser; no Python packages.
"""
import configparser
import json
import os
from pathlib import Path
import shlex
import shutil
import subprocess
import tempfile
import unittest

ROOT = Path(__file__).resolve().parent.parent
BASH = shutil.which("bash") or "bash"


def yaml(path):
    return json.loads(subprocess.check_output([
        "ruby", "-rjson", "-ryaml", "-e",
        "puts JSON.generate(YAML.safe_load_file(ARGV.fetch(0), aliases: false))", str(path),
    ], text=True))


def payload(root):
    (root / "packaging/applications").mkdir(parents=True)
    (root / "packaging/icons").mkdir(parents=True)
    shutil.copyfile(ROOT / "packaging/applications/rustifly.desktop",
                    root / "packaging/applications/rustifly.desktop")
    shutil.copyfile(ROOT / "packaging/icons/rustifly.svg", root / "packaging/icons/rustifly.svg")
    (root / "target/release").mkdir(parents=True)
    for name in ["rustifly", "target/release/rustifly"]:
        shutil.copyfile(shutil.which("true"), root / name)
    for name in ["LICENSE", "THIRD-PARTY-NOTICES.txt", "README.md"]:
        shutil.copyfile(ROOT / name, root / name)
    shutil.copytree(ROOT / "contrib/omarchy", root / "contrib/omarchy")
    (root / "packaging/flatpak").mkdir()
    shutil.copyfile(ROOT / "packaging/flatpak/rocks.rustifly.Rustifly.metainfo.xml",
                    root / "packaging/flatpak/rocks.rustifly.Rustifly.metainfo.xml")


class LauncherInstallTest(unittest.TestCase):
    def test_generated_aur_versions_start_at_the_requested_release(self):
        for package in ["rustifly", "rustifly-bin", "rustifly-git"]:
            with self.subTest(package=package), tempfile.TemporaryDirectory() as directory:
                recipe = Path(directory) / "PKGBUILD"
                template = (ROOT / f"packaging/arch/{package}/PKGBUILD.in").read_text()
                recipe.write_text(template.replace("@VERSION@", "9.8.7"), newline="\n")
                version = subprocess.check_output([
                    BASH, "-c", 'source "$1"; printf "%s" "$pkgver"', "check", recipe.as_posix(),
                ], text=True)
                self.assertEqual(version, "9.8.7")

    def check_launcher(self, prefix, desktop, window_class, icon, package="rustifly"):
        for name in ("LICENSE", "THIRD-PARTY-NOTICES.txt"):
            installed = prefix / "share/licenses" / package / name
            self.assertEqual(installed.read_bytes(), (ROOT / name).read_bytes())
        entries = list((prefix / "share/applications").glob("*.desktop"))
        self.assertEqual([p.name for p in entries], [desktop + ".desktop"])
        parser = configparser.ConfigParser(interpolation=None)
        parser.read(entries[0])
        entry = parser["Desktop Entry"]
        self.assertEqual(entry["Name"], "Rustifly")
        self.assertEqual(entry["Icon"], icon)
        self.assertEqual(entry["StartupWMClass"], window_class)
        self.assertEqual(entry["Exec"], "rustifly %u")
        self.assertIn("x-scheme-handler/spotify;", entry["MimeType"])
        icons = list((prefix / "share/icons/hicolor/scalable/apps").glob("*.svg"))
        self.assertEqual([p.name for p in icons], [icon + ".svg"])
        self.assertEqual(icons[0].read_bytes(), (ROOT / "packaging/icons/rustifly.svg").read_bytes())
        self.assertFalse((prefix / "bin/rustifly").is_symlink())
        self.assertTrue((prefix / "bin/rustifly").is_file())
        self.assertEqual([p.name for p in (prefix / "bin").iterdir()], ["rustifly"])

    def test_aur_payloads_install_the_launcher(self):
        for package in ["rustifly", "rustifly-bin", "rustifly-git"]:
            with self.subTest(package=package), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                if package.endswith("-bin"):
                    relative = "rustifly-v9.8.7-x86_64-unknown-linux-gnu"
                elif package.endswith("-git"):
                    relative = package
                else:
                    relative = "rustifly-9.8.7"
                payload(root / "src" / relative)
                template = ROOT / f"packaging/arch/{package}/PKGBUILD.in"
                (root / "PKGBUILD").write_text(template.read_text(), newline="\n")
                command = "source ./PKGBUILD; pkgver=9.8.7; package"
                subprocess.run([BASH, "-euc", command], check=True, cwd=root, env={
                    **os.environ, "CARCH": "x86_64", "srcdir": (root / "src").as_posix(),
                    "pkgdir": (root / "pkg").as_posix(),
                })
                self.check_launcher(root / "pkg/usr", "rustifly", "rustifly", "rustifly", package)

    def test_flatpak_install_commands_keep_app_id_and_icon_aligned(self):
        for manifest in ["rocks.rustifly.Rustifly.yml", "rocks.rustifly.Rustifly.bundle.yml"]:
            config = yaml(ROOT / "packaging/flatpak" / manifest)
            commands = config["modules"][-1]["build-commands"]
            with self.subTest(manifest=manifest), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                payload(root / "source")
                # Exercise installation only. Cargo build coverage belongs to
                # the app suites; this fixture supplies the completed input.
                commands_to_run = [c for c in commands if not c.startswith("cargo ")]
                prefix = shlex.quote((root / "app").as_posix()) + "/"
                command = "\n".join(c.replace("/app/", prefix) for c in commands_to_run)
                subprocess.run([BASH, "-euc", command], check=True, cwd=root / "source")
                self.check_launcher(root / "app", config["id"], config["id"], config["id"])

    def test_native_manifest_installs_the_launcher_and_icon(self):
        config = yaml(ROOT / "native-packages.yaml")
        licenses = {Path(c["src"]).name for c in config["nfpm"]["contents"]
                    if c["dst"] == "/usr/share/licenses/rustifly/"}
        self.assertEqual(licenses, {"LICENSE", "THIRD-PARTY-NOTICES.txt"})
        entries = [c for c in config["nfpm"]["contents"] if "/packaging/" in c["src"]]
        self.assertEqual(len(entries), 2)
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            payload(root / "rustifly-v9.8.7-linux-amd64")
            for entry in entries:
                pattern = entry["src"].replace("@PAYLOAD@/", "").replace("@VERSION@", "9.8.7").replace("@TARGET@", "linux-amd64")
                files = list(root.glob(pattern))
                self.assertEqual(len(files), 1)
                self.assertEqual(files[0].stem, "rustifly")
                self.assertTrue(entry["dst"].endswith("/"))


if __name__ == "__main__":
    unittest.main()
