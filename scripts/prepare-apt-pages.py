#!/usr/bin/env python3
"""Stage an offline allowlisted tree for foreignlands/creance-apt.

Use only approved signed snapshots. --previous takes the last *different*
version and its approved InRelease SHA256, also when renewing the current
version. This tool does not upload files or remove old releases.
"""
import argparse
import hashlib
import os
from pathlib import Path
import runpy
import shutil
import subprocess
import sys


# Share the signing script's verifier, without importing from the working directory.
repo = runpy.run_path(str(Path(__file__).with_name("build-apt-repository.py")))
MAX_FILE = 100 * 1024 * 1024
KEYRING = "creance-archive-keyring.gpg"
INDEXES = ("dists/stable/InRelease", "dists/stable/main/binary-amd64/Packages",
           "dists/stable/main/binary-amd64/Packages.gz")


def snapshot(path, pin, signer, *, current):
    version, digest, _ = repo["verified_snapshot"](path, pin, signer, current=current,
                                                    max_deb=MAX_FILE)
    package = repo["artifact"](version)
    files = {path / rel for rel in (*INDEXES, package)}
    # No arbitrary files, symlinks or hidden material may be copied to Pages.
    dirs = {parent for file in files for parent in file.parents if parent.is_relative_to(path)}
    for directory in dirs:
        for item in directory.iterdir():
            if item not in files and item not in dirs:
                sys.exit("unexpected file in signed snapshot")
    return version, package, digest


def stage(args):
    signer = repo["signing_identity"](args.signer)
    source = args.snapshot.absolute()
    version, package, _ = snapshot(source, args.pin, signer, current=True)
    previous = Path(args.previous[0]).absolute() if args.previous else None
    if previous:
        old, old_package, old_digest = snapshot(previous, args.previous[1], signer, current=False)
        if not repo["newer"](version, old):
            sys.exit("--previous requires an older version")
    with repo["new_directory"](args.destination, source, previous) as root:
        for name in (*INDEXES, package):
            (root / name).parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(source / name, root / name)
        # Verify staged bytes independently before making the directory visible.
        snapshot(root, args.pin, signer, current=True)
        if previous:
            shutil.copyfile(previous / old_package, root / old_package)
            with (root / old_package).open("rb") as f:
                if hashlib.file_digest(f, "sha256").hexdigest() != old_digest:
                    sys.exit("previous package changed during staging")

        public = subprocess.check_output(repo["GPG"] + [
            "--export-options", "export-minimal,no-export-attributes", "--export", signer + "!"])
        if not 0 < len(public) <= MAX_FILE:
            sys.exit("invalid public key export")
        (root / KEYRING).write_bytes(public)
        subprocess.run(["gpgv", "--keyring", (root / KEYRING).absolute(), root / INDEXES[0]],
                       check=True)
        (root / ".nojekyll").touch()
        (root / "creance.pref").write_text(
            "Package: creance\nPin: origin foreignlands.github.io\nPin-Priority: 100\n\n"
            "Package: *\nPin: origin foreignlands.github.io\nPin-Priority: -1\n")
        (root / "creance.sources").write_text(
            "Types: deb\nURIs: https://foreignlands.github.io/creance-apt/\n"
            "Suites: stable\nComponents: main\nArchitectures: amd64\n"
            f"Signed-By: /etc/apt/keyrings/{KEYRING} {signer}!\n")
    print(f"Prepared {version} for local review. No remote changes.")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__, allow_abbrev=False)
    parser.add_argument("snapshot", type=Path)
    parser.add_argument("pin", metavar="INRELEASE_SHA256")
    parser.add_argument("signer", metavar="SIGNING_FINGERPRINT")
    parser.add_argument("destination", type=Path, metavar="NEW_PUBLIC_ROOT")
    repo["publication_mode"](parser)
    os.umask(0o022)
    stage(parser.parse_args())
