"""Shared checks for an offline disk and the unprivileged, running guest."""
import hashlib
import os
from pathlib import Path
import re
import socket
import stat
import subprocess

OWNER = 0
# Pairs of actual first-boot file hashes, including the heredoc newline.
# 83d11fb and cbe761e used the same client, trust store and system units.
LEGACY = {
    (worker, "181049a217e3a9362006786fd40845930f3746c1fb4daec7b4343bdf63197acb")
    for worker in (
        "10c66df5957b871a27fdabf94bd78bcf79b6b3bac4529d8264a3606db8f2e3a6",
        "ef5a6e7b224f384b35a8daf29776fdde10d3d1a5e9508c31c7ebd5fd46c9e55e",
    )
}


class Refused(Exception):
    pass


def require(ok, message):
    if not ok:
        raise Refused(message)


def section(setup, tag):
    # Extract data from the trusted built-in setup template, never run it.
    start, end = f"<<'{tag}'\n", f"\n{tag}\n"
    require(setup.count(start) == setup.count(end) == 1, "invalid maintenance kit")
    return (setup.split(start)[1].split(end)[0] + "\n").encode()


def directory(path, *, traversable=False):
    s = path.lstat()
    require(stat.S_ISDIR(s.st_mode) and s.st_uid == OWNER and not s.st_mode & 0o022,
            f"unsafe directory: {path.name}")
    if traversable:
        require(s.st_mode & 0o111 == 0o111, f"inaccessible directory: {path.name}")


def regular(path, mode=0o644):
    s = path.lstat()
    require(stat.S_ISREG(s.st_mode) and stat.S_IMODE(s.st_mode) == mode
            and s.st_uid == OWNER and s.st_nlink == 1 and s.st_size <= 1024 * 1024,
            f"unexpected file: {path.name}")
    return path.read_bytes()


def validate_units(root, setup):
    units = root / "etc/systemd/system"
    for rel in ("etc", "etc/systemd", "etc/systemd/system", "etc/apparmor.d"):
        directory(root / rel)
    require(regular(units / "creance-desktop@.service") == section(setup, "SERVICE"),
            "modified worker unit")
    require(regular(root / "etc/apparmor.d/creance-desktops") == section(setup, "DESKTOP_ARMOR"),
            "modified desktop policy")
    socket = re.escape(section(setup, "SOCKET")).replace(b"@SESSION@", b"([a-z][a-z0-9_]{0,23})")
    match = re.fullmatch(socket, regular(units / "creance-desktop.socket"))
    require(match, "modified socket unit")
    # Read the offline account file as data, never use the rescue VM's NSS.
    entries = [line.split(b":") for line in regular(root / "etc/passwd").splitlines()]
    for name in (b"creance-desktop", match[1]):
        found = [row for row in entries if len(row) == 7 and row[0] == name]
        require(len(found) == 1 and found[0][2].isdigit(), "unknown guest account")
        uid = int(found[0][2])
        if name == b"creance-desktop":
            require(0 < uid < 1000 and found[0][5:] == [b"/nonexistent", b"/usr/sbin/nologin"],
                    "unexpected service account")
        else:
            require(1000 <= uid < 65534 and found[0][6] == b"/bin/sh", "unexpected session account")
    return uid


def service_parent(root):
    for rel in (".", "usr", "usr/local", "usr/local/lib"):
        directory(root / rel, traversable=rel != ".")
    return root / "usr/local/lib"


def service_files(setup):
    return {name: section(setup, tag) for name, tag in (
        ("request", "REQUEST"), ("trust.json", "TRUST"), ("installer.py", "INSTALLER"))}


def digests(files):
    return {name: hashlib.sha256(data).hexdigest() for name, data in files.items()}


def classify(path, expected):
    directory(path, traversable=True)
    require(stat.S_IMODE(path.stat().st_mode) == 0o755, "unexpected service permissions")
    names = {p.name for p in path.iterdir()}
    require(names in (set(expected), set(expected) | {"update-v1"}), "unknown service layout")
    actual = digests({n: regular(path / n, 0o755 if n == "request" else 0o644) for n in expected})
    if "update-v1" in names:
        link = path / "update-v1"
        require(actual == expected and link.is_symlink() and link.lstat().st_uid == OWNER
                and os.readlink(link) == "request", "mixed or changed installer")
        return "current"
    hashes = tuple(actual[n] for n in ("installer.py", "request"))
    require(hashes in LEGACY and actual["trust.json"] == expected["trust.json"],
            "unrecognized legacy installer")
    return "legacy"


def check_unit(unit, *, template=False):
    # is-active accepts any one active unit. Check each individually and look
    # for effective overrides, including vendor and runtime drop-in directories.
    try:
        raw = subprocess.check_output(
            ["/usr/bin/systemctl", "show", "--all", "--no-pager",
             "-p", "LoadState,ActiveState,NeedDaemonReload,FragmentPath,DropInPaths", unit],
            env={"PATH": "/usr/bin:/bin", "LC_ALL": "C"}, text=True, timeout=3,
            stderr=subprocess.DEVNULL)
    except subprocess.SubprocessError as exc:
        raise Refused("systemd check unavailable") from exc
    fields = dict(line.split("=", 1) for line in raw.splitlines())
    fragment = unit.replace("@probe.", "@.") if template else unit
    require(fields.get("LoadState") == "loaded" and fields.get("DropInPaths") == ""
            and fields.get("NeedDaemonReload") == "no"
            and fields.get("FragmentPath") == "/etc/systemd/system/" + fragment,
            "unexpected service configuration")
    if not template:
        require(fields.get("ActiveState") == "active", "inactive unit")


def verify_live(root, setup, expected):
    uid = os.geteuid()
    require(uid != 0 and uid == validate_units(root, setup), "use the original session account")
    live = service_parent(root) / "creance-desktop"
    service = classify(live, expected)
    endpoint = root / "run/creance-desktop.sock"

    def socket_inode():
        info = endpoint.lstat()
        require(stat.S_ISSOCK(info.st_mode) and info.st_uid == uid
                and stat.S_IMODE(info.st_mode) == 0o600, "unexpected socket")
        return info.st_ino

    inode = socket_inode()
    check_unit("egress-lock.service")
    check_unit("creance-desktop.socket")
    check_unit("creance-desktop@probe.service", template=True)
    # For both pinned worker generations the empty command fails before
    # locking, touching any installation, or resolving download sources.
    with socket.socket(socket.AF_UNIX) as conn:
        conn.settimeout(5)
        conn.connect(str(endpoint))
        conn.sendall(b"\n")
        with conn.makefile("rb") as response:
            require(response.readline(128) == "不支持此桌面客户端\n".encode(), "worker did not answer")
    require(socket_inode() == inode and classify(live, expected) == service, "service changed")
    return service
