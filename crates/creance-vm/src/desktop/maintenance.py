#!/usr/bin/python3 -IB
"""Offline maintenance of a stopped guest copy in a separate rescue VM."""
import argparse
import base64
import ctypes
import fcntl
import shutil
import tempfile

# @SERVICE_READ@

ROOT = Path("/mnt/creance-guest")


def payload():
    return base64.b64decode("@PAYLOAD@", validate=True).decode()


def exchange(a, b):
    rename = ctypes.CDLL(None, use_errno=True).renameat2
    if rename(-100, os.fsencode(a), -100, os.fsencode(b), 2):  # RENAME_EXCHANGE
        err = ctypes.get_errno()
        raise OSError(err, os.strerror(err))


def stage(slot, files, expected, parent_fd):
    tmp = Path(tempfile.mkdtemp(prefix=".creance-service-", dir=slot.parent))
    try:
        for name, contents in files.items():
            with (tmp / name).open("xb") as f:
                f.write(contents)
                f.flush()
                os.fchmod(f.fileno(), 0o755 if name == "request" else 0o644)
                os.fsync(f.fileno())
        (tmp / "update-v1").symlink_to("request")
        tmp.chmod(0o755)
        classify(tmp, expected)
        fd = os.open(tmp, os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            os.fsync(fd)
        finally:
            os.close(fd)
        # Never replace a pre-existing slot, even an empty directory.
        rename = ctypes.CDLL(None, use_errno=True).renameat2
        if rename(-100, os.fsencode(tmp), -100, os.fsencode(slot), 1):
            err = ctypes.get_errno()
            raise OSError(err, os.strerror(err))
        os.fsync(parent_fd)
    finally:
        if tmp.exists():
            shutil.rmtree(tmp)


def maintain(root, action, setup):
    require(action in ("check", "upgrade", "rollback"), "unsupported action")
    parent = service_parent(root)
    live = parent / "creance-desktop"
    slot = parent / ".creance-desktop.rollback"
    fd = os.open(parent, os.O_DIRECTORY | os.O_NOFOLLOW)
    try:
        fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        files = service_files(setup)
        expected = digests(files)
        validate_units(root, setup)
        before = classify(live, expected)
        saved = classify(slot, expected) if os.path.lexists(slot) else None
        require(saved != before, "ambiguous recovery slot")
        target = "current" if action == "upgrade" else "legacy"
        if action == "check" or before == target:
            return before
        if saved is None:
            require(action == "upgrade", "no previous service to restore")
            stage(slot, files, expected, fd)
        # A crash on either side of the exchange leaves a complete pair.
        require(classify(slot, expected) == target, "unexpected recovery slot")
        exchange(live, slot)
        try:
            os.fsync(fd)
            require(classify(live, expected) == target and classify(slot, expected) == before,
                    "service verification failed")
        except BaseException:
            exchange(live, slot)
            os.fsync(fd)
            raise
        return target
    finally:
        os.close(fd)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("action", choices=("check", "upgrade", "rollback", "verify"))
    args = parser.parse_args()
    try:
        if args.action == "verify":
            setup = payload()
            print(verify_live(Path("/"), setup, digests(service_files(setup))))
            return
        require(os.geteuid() == 0 and ROOT.resolve() == ROOT and ROOT.is_mount()
                and ROOT.stat().st_dev != Path("/").stat().st_dev,
                "mount an offline guest copy at /mnt/creance-guest in the rescue VM")
        flags = os.ST_NODEV | os.ST_NOSUID | os.ST_NOEXEC
        require(os.statvfs(ROOT).f_flag & flags == flags, "use nodev,nosuid,noexec")
        print(maintain(ROOT, args.action, payload()))
    except (Refused, OSError, ValueError) as error:
        parser.exit(1, f"Not confirmed. Keep the original disk and verify the copy: {error}\n")


if __name__ == "__main__":
    main()
