"""Sign Rustifly Windows release checksums with the publisher's DPAPI-protected key.

Run on the publisher's Windows account with cryptography and pywin32 installed.
Initialize once with 'init <new-public-key-file>'. Never replace a release key
automatically. Existing installs only accept updates signed by their pinned key.
"""
import argparse
import hashlib
import os
from pathlib import Path
import re
import zipfile

from cryptography.hazmat.primitives.asymmetric.ed25519 import Ed25519PrivateKey, Ed25519PublicKey
from cryptography.hazmat.primitives.serialization import Encoding, NoEncryption, PrivateFormat, PublicFormat
import win32crypt

STORE = Path(os.environ["LOCALAPPDATA"]) / "zekovdev/Rustifly-Signing/update-v1.dpapi"
PIN = Path(__file__).resolve().parents[2] / "assets/update-public-key.hex"
NAME = re.compile(r"rustifly-v(\d+\.\d+\.\d+)-x86_64-pc-windows-msvc")


def public(key):
    return key.public_key().public_bytes(Encoding.Raw, PublicFormat.Raw)


def load():
    _, seed = win32crypt.CryptUnprotectData(STORE.read_bytes(), None, None, None, 1)
    return Ed25519PrivateKey.from_private_bytes(seed)


def initialize(destination):
    if STORE.exists() or destination.exists():
        raise SystemExit("Key already exists. Initialization refused.")
    STORE.parent.mkdir(parents=True, exist_ok=True)
    key = Ed25519PrivateKey.generate()
    seed = key.private_bytes(Encoding.Raw, PrivateFormat.Raw, NoEncryption())
    protected = win32crypt.CryptProtectData(seed, "Rustifly release signing", None, None, None, 1)
    with STORE.open("xb") as file:
        file.write(protected)
    if public(load()) != public(key):
        raise SystemExit("Key verification failed")
    with destination.open("x", encoding="ascii", newline="\n") as file:
        file.write(public(key).hex() + "\n")


def checksums(folder):
    packages = sorted(folder.glob("*.msi"))
    if len(packages) != 1 or not NAME.fullmatch(packages[0].stem):
        raise SystemExit("Expected one Rustifly x64 MSI")
    portable = packages[0].with_suffix(".zip")
    with zipfile.ZipFile(portable) as archive:
        files = archive.namelist()
        # fastframe-update extracts <release-stem>/rustifly.exe by name.
        expected = ["rustifly.exe", "LICENSE", "THIRD-PARTY-NOTICES.txt",
                    "Getting started.txt", "rustifly-portable.txt"]
        if sorted(files) != sorted(f"{portable.stem}/{name}" for name in expected):
            raise SystemExit("Unexpected portable payload")
        if archive.testzip() is not None:
            raise SystemExit("ZIP integrity check failed")
    packages.append(portable)
    return "".join(f"{hashlib.sha256(f.read_bytes()).hexdigest()}  {f.name}\n"
                   for f in packages).encode("ascii")


def verify(folder):
    pin = bytes.fromhex(PIN.read_text(encoding="ascii").strip())
    payload = (folder / "checksums.txt").read_bytes()
    Ed25519PublicKey.from_public_bytes(pin).verify((folder / "checksums.txt.sig").read_bytes(), payload)
    if checksums(folder) != payload:
        raise SystemExit("The signed checksums do not match the release packages")


def sign(folder):
    payload = checksums(folder)
    key = load()
    if public(key) != bytes.fromhex(PIN.read_text(encoding="ascii").strip()):
        raise SystemExit("Signing key does not match the app's public key")
    signature = key.sign(payload)
    key.public_key().verify(signature, payload)
    (folder / "checksums.txt").write_bytes(payload)
    (folder / "checksums.txt.sig").write_bytes(signature)
    verify(folder)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    actions = {"init": initialize, "sign": sign, "verify": verify}
    parser.add_argument("action", choices=actions)
    parser.add_argument("path", type=Path)
    args = parser.parse_args()
    actions[args.action](args.path.resolve())
