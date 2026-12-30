#!/usr/bin/env python3
"""Publisher-only renewal. Run from a private directory with a pinned snapshot."""
import argparse
import base64
from datetime import datetime, timedelta, timezone
from email.parser import Parser
from email.utils import parsedate_to_datetime
import fcntl
import hashlib
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile

repo = runpy.run_path(str(Path(__file__).with_name("build-apt-repository.py")))
INDEX = Path("dists/stable/InRelease")
API = "repos/foreignlands/creance-apt/contents/" + str(INDEX)
JOURNAL = Path("renewal.json")


def digest(data):
    return hashlib.sha256(data).hexdigest()


def password():
    value = subprocess.check_output(
        ["/usr/bin/secret-tool", "lookup", "application", "creance-apt-publisher",
         "purpose", "archive-20261230"], timeout=20).strip()
    if not value:
        sys.exit("signing keyring is locked")
    return value


def persist(path, data):
    with tempfile.NamedTemporaryFile(dir=".", delete=False) as f:
        f.write(data)
        f.flush()
        os.fsync(f.fileno())
    os.replace(f.name, path)
    fd = os.open(".", os.O_DIRECTORY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


def record(pin, confirmed, pending=None):
    persist(JOURNAL, json.dumps({"pin": pin, "confirmed": confirmed, "pending": pending}).encode())


def renew(snapshot, pin, signer, now, fetch, publish, unlock):
    # Always derive index bytes from the approved LOCAL release, never from GitHub.
    _, _, indexes = repo["verified_snapshot"](snapshot, pin, signer)
    accepted, pending = pin, None
    if JOURNAL.exists():
        state = json.loads(JOURNAL.read_bytes())
        if state["pin"] != pin:
            sys.exit("new release needs separate approval and state")
        accepted, pending = state["confirmed"], state["pending"]
    live = fetch()
    seen = digest(live)
    if pending and seen == pending:
        # Acknowledgement can arrive after the whole validity interval.
        accepted, pending = pending, None
        record(pin, accepted)
    if seen != accepted:
        sys.exit("remote diverged from approved history")
    release = Parser().parsestr(repo["verify"](live, signer).decode())
    expiry = parsedate_to_datetime(release["Valid-Until"])
    if not pending and expiry > now + timedelta(days=4):
        return accepted
    if parsedate_to_datetime(release["Date"]) >= now:
        sys.exit("issuer clock is behind signed release")
    if pending:
        signed = repo["previous_file"](Path(pending)).read_bytes()
        if digest(signed) != pending:
            sys.exit("pending release mismatch")
        queued = Parser().parsestr(repo["verify"](signed, signer).decode())
        # Only discard an expired attempt if the remote still matches accepted.
        if parsedate_to_datetime(queued["Valid-Until"]) <= now:
            pending = None
    if not pending:
        with tempfile.TemporaryDirectory(dir=".") as tmp:
            pending = repo["sign_release"](Path(tmp), indexes, signer, passphrase=unlock())
            signed = (Path(tmp) / INDEX).read_bytes()
    renewed = Parser().parsestr(repo["verify"](signed, signer).decode())
    if parsedate_to_datetime(renewed["Valid-Until"]) <= max(expiry, now):
        sys.exit("renewal would not extend validity, review clock and history")
    if not Path(pending).exists():
        persist(Path(pending), signed)
    record(pin, accepted, pending)
    publish(live, signed)
    if digest(fetch()) != pending:
        sys.exit("publication not confirmed, reconcile next run")
    record(pin, pending)
    return pending


def github(*args, body=None):
    data = subprocess.check_output(
        ["/usr/bin/gh", "api", "--hostname", "github.com", *args],
        input=body, timeout=55)
    return json.loads(data)


def fetch():
    item = github(API + "?ref=main")
    if item["type"] != "file" or item["size"] > repo["MAX_INDEX"]:
        sys.exit("unexpected GitHub index")
    return base64.b64decode(item["content"])


def publish(previous, signed):
    old = github(API + "?ref=main")
    if base64.b64decode(old["content"]) != previous:
        sys.exit("upstream changed during signing")
    github(API, "-X", "PUT", "--input", "-", body=json.dumps({
        "branch": "main", "message": "Renew signed Creance archive metadata",
        "sha": old["sha"], "content": base64.b64encode(signed).decode()
    }).encode())


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("signer")
    parser.add_argument("pin")
    args = parser.parse_args()
    os.umask(0o077)
    signer = repo["signing_identity"](args.signer)
    with Path("renew.lock").open("a") as lock:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        confirmed = renew(Path("approved").absolute(), args.pin, signer,
                          datetime.now(timezone.utc), fetch, publish, password)
        public = subprocess.check_output(
            ["/usr/bin/curl", "-q", "-fsS", "--max-time", "45", "--max-filesize", "1048576",
             "https://foreignlands.github.io/creance-apt/" + str(INDEX)])
        if digest(public) != confirmed:
            sys.exit("Pages not yet serving confirmed index, retry later")
        print("Verified GitHub and Pages InRelease SHA256", confirmed)


if __name__ == "__main__":
    main()
