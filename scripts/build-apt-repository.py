#!/usr/bin/env python3
"""Make a new offline Ubuntu stable snapshot from one already verified release deb.

Set GNUPGHOME to a private signing directory. Use independent release approval
records for the deb SHA256 and the last signed InRelease SHA256. Update that
record after each publication. Renew the index before its seven-day expiry.
"""
import argparse
import ctypes
import gzip
import hashlib
import os
import re
import shutil
import subprocess
import sys
import tempfile
import tomllib
from contextlib import contextmanager, nullcontext
from datetime import datetime, timedelta, timezone
from email.parser import Parser
from email.utils import format_datetime, parsedate_to_datetime
from pathlib import Path


GPG = ["gpg", "--no-options", "--batch", "--no-tty", "--no-auto-key-retrieve"]
VERSION = re.compile(r"[0-9]+\.[0-9]+\.[0-9]+")
BINARY = "main/binary-amd64"
MAX_INDEX = 1024 * 1024
MAX_DEB = 256 * 1024 * 1024


def verify(signed, signer):
    # Only consume the bytes GnuPG actually verified. A clearsigned file may
    # also contain unauthenticated text outside the signed message.
    result = subprocess.run(GPG + ["--status-fd", "2", "--output", "-", "--verify"],
                            input=signed, capture_output=True)
    status = result.stderr.decode(errors="replace").splitlines()
    if result.returncode or not any(line.startswith("[GNUPG:] GOODSIG ") for line in status):
        sys.exit("invalid release signature")
    fingerprints = [s.split()[2] for s in status if s.startswith("[GNUPG:] VALIDSIG ")]
    if fingerprints != [signer]:
        sys.exit("unexpected signing key")
    return result.stdout


def artifact(version):
    return f"pool/main/c/creance/creance_{version}_amd64.deb"


def previous_file(path, limit=MAX_INDEX):
    if (path.resolve() != path.absolute() or not path.is_file()
            or path.stat().st_size > limit):
        sys.exit("missing, unsafe or oversized previous snapshot file")
    return path


def verified_snapshot(snapshot, pin, signer, *, current=False, max_deb=MAX_DEB):
    # This is the last approved publication, not a client update source.
    # Even after Valid-Until, its version floor remains in force.
    stable = Path(snapshot) / "dists/stable"
    signed = previous_file(stable / "InRelease").read_bytes()
    if hashlib.sha256(signed).hexdigest() != pin.lower():
        sys.exit("previous InRelease differs from the approved digest")
    release = Parser().parsestr(verify(signed, signer).decode())
    identity = {"Origin": "Creance", "Label": "Creance", "Suite": "stable",
                "Codename": "stable", "Architectures": "amd64", "Components": "main"}
    if any(release.get_all(k) != [v] for k, v in identity.items()):
        sys.exit("wrong previous repository identity")
    if current and parsedate_to_datetime(release["Valid-Until"]) <= datetime.now(timezone.utc):
        sys.exit("expired release, renew the signed metadata before publishing")
    indexes = {}
    checksums = []
    for name in ("Packages", "Packages.gz"):
        path = f"{BINARY}/{name}"
        data = previous_file(stable / path).read_bytes()
        indexes[name] = data
        checksums.append(f" {hashlib.sha256(data).hexdigest()} {len(data)} {path}")
    if release.get_all("SHA256") != ["\n" + "\n".join(checksums)]:
        sys.exit("previous package index mismatch")

    package = Parser().parsestr(indexes["Packages"].decode())
    old = package.get("Version", "")
    if not VERSION.fullmatch(old):
        sys.exit("invalid previous version")
    deb = previous_file(Path(snapshot) / artifact(old), max_deb)
    with deb.open("rb") as f:
        old_digest = hashlib.file_digest(f, "sha256").hexdigest()
    validate_package(package, old, deb, old_digest, "previous package mismatch")
    return old, old_digest, indexes


def newer(version, old):
    return subprocess.run(["dpkg", "--compare-versions", version, "gt", old]).returncode == 0


def validate_package(record, version, deb, digest, error):
    expected = {"Package": "creance", "Architecture": "amd64", "Version": version,
                "Filename": artifact(version), "Size": str(deb.stat().st_size), "SHA256": digest}
    if record.get_payload() or any(record.get_all(k) != [v] for k, v in expected.items()):
        sys.exit(error)


def packages(root, source, expected_sha256, previous, signer):
    cargo = tomllib.loads((Path(__file__).resolve().parents[1] / "Cargo.toml").read_text())
    version = cargo["workspace"]["package"]["version"]
    if not VERSION.fullmatch(version):
        sys.exit("expected a stable numeric release version")
    refresh = None
    if previous:
        old, digest, indexes = verified_snapshot(*previous, signer)
        if old == version:
            if digest != expected_sha256:
                sys.exit("same version must retain identical contents")
            refresh = indexes
        elif not newer(version, old):
            sys.exit("refusing a downgrade")
    deb = root / artifact(version)
    deb.parent.mkdir(parents=True)
    shutil.copyfile(source, deb)
    # Verify the staged bytes before asking dpkg to parse or GnuPG to sign.
    with deb.open("rb") as f:
        if hashlib.file_digest(f, "sha256").hexdigest() != expected_sha256:
            sys.exit("SHA256 mismatch against approved release")
    if refresh:
        return refresh
    index = subprocess.check_output(
        ["dpkg-scanpackages", "--hash", "sha256", "pool"], cwd=root)
    record = Parser().parsestr(index.decode("utf-8"))
    validate_package(record, version, deb, expected_sha256,
                     f"unexpected package, expected creance {version} amd64")
    return {"Packages": index, "Packages.gz": gzip.compress(index, mtime=0)}


def sign_release(root, indexes, signer, *, passphrase=None):
    stable = root / "dists/stable"
    binary = stable / BINARY
    binary.mkdir(parents=True)
    now = datetime.now(timezone.utc)
    release = (
        "Origin: Creance\nLabel: Creance\nSuite: stable\nCodename: stable\n"
        f"Date: {format_datetime(now, usegmt=True)}\n"
        f"Valid-Until: {format_datetime(now + timedelta(days=7), usegmt=True)}\n"
        "Architectures: amd64\nComponents: main\nSHA256:\n"
    )
    for name, data in indexes.items():
        if len(data) > MAX_INDEX:
            sys.exit("oversized package index")
        path = binary / name
        path.write_bytes(data)
        release += f" {hashlib.sha256(data).hexdigest()} {len(data)} {path.relative_to(stable)}\n"

    # The ! binds signing to this exact key, including when selecting a subkey.
    signed = stable / "InRelease"
    # Keep keyring data out of argv, environment, log and signed input.
    with (os.fdopen(os.memfd_create("apt-sign"), "w+b")
          if passphrase is not None else nullcontext()) as secret:
        options, descriptors = [], ()
        if secret is not None:
            secret.write(passphrase)
            secret.seek(0)
            options = ["--pinentry-mode", "loopback", "--passphrase-fd", str(secret.fileno())]
            descriptors = (secret.fileno(),)
        try:
            subprocess.run(GPG + options + ["--local-user", signer + "!", "--digest-algo", "SHA256",
                                            "--output", signed, "--clearsign"],
                           check=True, input=release.encode(), pass_fds=descriptors)
        except subprocess.CalledProcessError:
            sys.exit("signing failed or signature could not be verified")
    contents = signed.read_bytes()
    if verify(contents, signer) != release.encode():
        sys.exit("signed release does not match the prepared index")
    return hashlib.sha256(contents).hexdigest()


def signing_identity(fingerprint):
    if not re.fullmatch(r"[0-9A-Fa-f]{40}", fingerprint):
        sys.exit("provide the full OpenPGP signing key fingerprint")
    home = Path(os.environ.get("GNUPGHOME", ""))
    if (not home.is_absolute() or home.resolve() != home or not home.is_dir()
            or home.stat().st_uid != os.geteuid() or home.stat().st_mode & 0o077):
        sys.exit("set GNUPGHOME to a private publisher-owned directory")
    return fingerprint.upper()


@contextmanager
def new_directory(destination, *sources):
    if os.path.lexists(destination):
        sys.exit("output already exists")
    if destination.parent.resolve(strict=True) != destination.parent.absolute():
        sys.exit("output parent must be a real directory without symlinks or '..'")
    if any(destination.absolute().is_relative_to(Path(src).resolve())
           for src in sources if src is not None):
        sys.exit("output must not be inside an input snapshot")
    # A normal rename could overwrite an empty directory created during signing.
    rename = ctypes.CDLL(None, use_errno=True).renameat2
    with tempfile.TemporaryDirectory(prefix=".apt-", dir=destination.parent) as tmp:
        root = Path(tmp) / "repository"
        yield root
        at_fdcwd, noreplace = -100, 1
        if rename(at_fdcwd, os.fsencode(root), at_fdcwd, os.fsencode(destination), noreplace):
            error = ctypes.get_errno()
            raise OSError(error, os.strerror(error), str(destination))


def build(deb, expected_sha256, fingerprint, destination, previous, *, passphrase=None):
    if not re.fullmatch(r"[0-9A-Fa-f]{64}", expected_sha256):
        sys.exit("provide the full approved EXPECTED_SHA256")
    signer = signing_identity(fingerprint)
    if deb.is_symlink() or not deb.is_file() or deb.stat().st_size > MAX_DEB:
        sys.exit("expected a verified regular deb file (up to 256 MiB)")
    with new_directory(destination, previous[0] if previous else None) as root:
        indexes = packages(root, deb, expected_sha256.lower(), previous, signer)
        digest = sign_release(root, indexes, signer, passphrase=passphrase)
    print(f"InRelease SHA256 {digest}")


def publication_mode(parser):
    mode = parser.add_mutually_exclusive_group(required=True)
    mode.add_argument("--initial", dest="previous", action="store_const", const=(),
                      help="first publication only")
    mode.add_argument("--previous", nargs=2, metavar=("SNAPSHOT", "INRELEASE_SHA256"))


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("deb", metavar="DEB", type=Path)
    parser.add_argument("digest", metavar="EXPECTED_SHA256")
    parser.add_argument("signer", metavar="SIGNING_FINGERPRINT")
    parser.add_argument("destination", metavar="NEW_DIR", type=Path)
    publication_mode(parser)
    args = parser.parse_args()
    os.umask(0o022)
    build(args.deb, args.digest, args.signer, args.destination, args.previous)
