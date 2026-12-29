"""One request per systemd activation, running as a separate unprivileged guest user."""
import base64
from concurrent.futures import ThreadPoolExecutor, as_completed
import ctypes
import datetime
import email.parser
import email.utils
import fcntl
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import socket
import stat
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
from typing import NamedTuple


ROOT = Path("/var/lib/creance-desktops")
TRUST = json.loads(Path(__file__).with_name("trust.json").read_text())
LIMIT = 1024 * 1024 * 1024
APT = {
    "claude-desktop": ("https://downloads.claude.ai/claude-desktop/apt/stable", (19, 56994, 1)),
    "chatgpt": ("https://persistent.oaistatic.com/codex-app-prod/linux/deb", (26, 1218, 42203)),
}
# The managed layout never supplies a CLI on PATH. Validate the real native
# executable as well as any launcher or companion it needs.
PROGRAMS = {
    "claude-desktop": ("usr/lib/claude-desktop/claude-desktop",),
    "chatgpt": ("usr/lib/chatgpt/codex-launcher", "usr/lib/chatgpt/ChatGPT"),
    "opencode-desktop": ("usr/bin/opencode", "usr/share/opencode/opencode-cli"),
}


class Refused(Exception):
    """Only fixed messages may go back to the workbench."""


class Package(NamedTuple):
    url: str
    digest: str
    size: int
    version: str


def require(condition, message="软件包签名校验失败"):
    if not condition:
        raise Refused(message)


def architecture():
    arch = subprocess.check_output(["dpkg", "--print-architecture"], timeout=5).decode().strip()
    require(arch in ("amd64", "arm64"), "不支持当前来宾架构")
    return arch


# Reserve time to verify and publish before systemd stops the worker at 840 s.
DOWNLOAD_SECONDS = 720
CHUNK = 2 * 1024 * 1024
ATTEMPTS = 5
INTERRUPTED = "下载中断或超时，再次点击可续传已保存的分段"
CURL = (
    "curl", "-q", "--noproxy", "*", "--proto", "=https", "--proto-redir", "=https",
    "--location", "--max-redirs", "5", "--fail", "--silent", "--connect-timeout", "12",
)


def run_curl(args, timeout):
    result = subprocess.run([*CURL, *args], stdout=subprocess.PIPE,
                            stderr=subprocess.DEVNULL, timeout=timeout)
    require(result.returncode != 23, "下载文件写入失败，请检查来宾磁盘空间和权限")
    return result


def metadata_download(url, path, limit):
    # Indexes and signatures are small and always fetched anew.
    result = run_curl([
        "--max-time", "30", "--max-filesize", str(limit), "--retry", "2",
        "--output", path, url,
    ], timeout=100)
    require(result.returncode == 0 and 0 < path.stat().st_size <= limit,
            "下载签名索引失败，请检查来宾网络后重试")


def resume_directory(root, name, arch, pkg):
    # The URL is the original registry URL, never a temporary redirect.
    identity = json.dumps([arch, *pkg, CHUNK], separators=(",", ":")).encode()
    prefix = f".resume-{name}-"
    cache = root / (prefix + hashlib.sha256(identity).hexdigest())
    for old in root.glob(prefix + "*"):
        if old != cache and re.fullmatch("[a-f0-9]{64}", old.name[len(prefix):]):
            require(old.is_dir() and not old.is_symlink(), "下载目录异常，已保留原文件")
            shutil.rmtree(old)
    cache.mkdir(mode=0o700, exist_ok=True)
    st = cache.lstat()
    require(stat.S_ISDIR(st.st_mode) and st.st_uid == os.geteuid() and not st.st_mode & 0o077,
            "下载目录权限异常，已保留原文件")
    return cache


def download_range(pkg, target, start, end, deadline):
    # A truncated response is useful only when the final server explicitly
    # confirmed the exact interval. Never append a redirect, error page or a
    # full HTTP 200 to an existing prefix. Never log redirected URLs.
    remaining = deadline - time.monotonic()
    require(remaining >= 1, INTERRUPTED)
    limit = end - start + 1
    seconds = min(60, int(remaining))
    result = run_curl([
        "--max-time", str(seconds), "--speed-time", "15", "--speed-limit", "16384",
        "--max-filesize", str(limit), "--range", f"{start}-{end}",
        "--header", "Accept-Encoding: identity",
        "--write-out", "%{response_code}\\n%header{content-range}\\n%header{content-encoding}\\n",
        "--output", target, pkg.url,
    ], timeout=seconds + 5)
    fields = result.stdout.splitlines()
    if not fields or fields[0] != b"206":
        require(not fields or fields[0] not in (b"200", b"416"),
                "服务器未确认下载范围，请稍后重试")
        return 0
    require(len(fields) == 3 and fields[1].lower() == f"bytes {start}-{end}/{pkg.size}".encode()
            and fields[2].lower() in (b"", b"identity"), "服务器未确认下载范围，请稍后重试")
    size = target.stat().st_size if target.exists() else 0
    if result.returncode == 0:
        require(size == limit, "下载分段不完整")
    elif result.returncode not in (18, 28, 56, 92):
        return 0
    require(size <= limit, "下载分段过大")
    return size


def assemble_package(pkg, path, cache, deadline, chunk=CHUNK):
    # Only an authenticated index or release attestation chooses the identity
    # and size. Each part length gives the next offset within its range.
    stopped = threading.Event()

    def fetch(base):
        end = min(pkg.size, base + chunk) - 1
        part = cache / str(base)
        target = path.parent / f"range-{base}"
        failures = 0
        try:
            if os.path.lexists(part):
                st = part.lstat()
                require(stat.S_ISREG(st.st_mode) and st.st_nlink == 1 and st.st_size <= end-base+1,
                        "下载分段异常，已保留原文件")
            with part.open("ab") as out:
                start = base + out.tell()
                while start <= end and not stopped.is_set():
                    target.unlink(missing_ok=True)
                    size = download_range(pkg, target, start, end, deadline)
                    if not size:
                        failures += 1
                        require(failures < ATTEMPTS, INTERRUPTED)
                        stopped.wait(min(2 ** (failures - 1), max(0, deadline - time.monotonic())))
                        continue
                    with target.open("rb") as data:
                        shutil.copyfileobj(data, out, 256 * 1024)
                    out.flush()
                    os.fsync(out.fileno())
                    target.unlink()
                    start += size
                    failures = 0
            return part
        except Exception:
            stopped.set()
            raise

    with ThreadPoolExecutor(max_workers=8) as pool:
        pending = [pool.submit(fetch, offset) for offset in range(0, pkg.size, chunk)]
        try:
            for task in as_completed(pending):
                task.result()
        finally:
            stopped.set()
            for task in pending:
                task.cancel()
    with path.open("xb") as out:
        for task in pending:
            with task.result().open("rb") as data:
                shutil.copyfileobj(data, out, 256 * 1024)


def check_release(trust, work, signed, signature):
    key = work / "vendor.gpg"
    key.write_bytes(base64.b64decode(trust["key"], validate=True))
    (work / "Release").write_bytes(signed)
    (work / "Release.gpg").write_bytes(signature)
    result = subprocess.run([
        "gpgv", "--homedir", work, "--keyring", key, "--status-fd", "1",
        work / "Release.gpg", work / "Release",
    ], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL, timeout=10)
    valid = [line.split() for line in result.stdout.decode("ascii", "replace").splitlines()
             if line.startswith("[GNUPG:] VALIDSIG ")]
    require(result.returncode == 0 and len(valid) == 1 and len(valid[0]) >= 12)
    require(valid[0][-1] == trust["fingerprint"] and valid[0][9] in ("8", "9", "10"))


def field(headers, name):
    values = headers.get_all(name, [])
    require(len(values) == 1, "仓库索引字段缺失或重复")
    return values[0].strip()


def apt_package(name, arch, release, index, now):
    base, floor = APT[name]
    parser = email.parser.Parser()
    headers = parser.parsestr(release, headersonly=True)
    require(field(headers, "Suite") == "stable")
    issued = email.utils.parsedate_to_datetime(field(headers, "Date"))
    require(-datetime.timedelta(minutes=10) <= now-issued <= datetime.timedelta(days=30),
            "仓库索引已过期或来宾时间不正确")
    if "Valid-Until" in headers:
        require(now < email.utils.parsedate_to_datetime(field(headers, "Valid-Until")),
                "仓库索引已过期")
    target = f"main/binary-{arch}/Packages"
    rows = [line.split() for line in field(headers, "SHA256").splitlines()]
    expected = [hashlib.sha256(index).hexdigest(), str(len(index)), target]
    require([row for row in rows if row[-1:] == [target]] == [expected], "仓库索引校验失败")
    candidates = {}
    for block in index.decode().strip().split("\n\n"):
        pkg = parser.parsestr(block, headersonly=True)
        if field(pkg, "Package") != name or field(pkg, "Architecture") != arch:
            continue
        version = field(pkg, "Version")
        if not re.fullmatch(VERSION, version):
            continue
        number = tuple(map(int, version.split(".")))
        if number < floor:
            continue
        filename = f"pool/main/c/{name}/{name}_{version}_{arch}.deb"
        require(field(pkg, "Filename") == filename and number not in candidates)
        size = int(field(pkg, "Size"))
        digest = field(pkg, "SHA256")
        require(0 < size <= LIMIT and re.fullmatch("[a-f0-9]{64}", digest))
        candidates[number] = Package(f"{base}/{filename}", digest, size, version)
    require(candidates, "未找到受支持的签名版本")
    return candidates[max(candidates)]


def github_package(proof, arch, work):
    # A single immutable release. The pinned key is the verified leaf of
    # the GitHub release attestation. Never trust a key from the download.
    payload = base64.b64decode(proof["payload"], validate=True)
    pae = b"DSSEv1 28 application/vnd.in-toto+json %d " % len(payload) + payload
    key = work / "signer.pem"
    key.write_text(proof["publicKey"])
    sig = work / "signature"
    sig.write_bytes(base64.b64decode(proof["signature"], validate=True))
    result = subprocess.run(["openssl", "dgst", "-sha256", "-verify", key, "-signature", sig],
                            input=pae, capture_output=True, timeout=10)
    require(result.returncode == 0)
    statement = json.loads(payload)
    predicate = statement["predicate"]
    require(statement["_type"] == "https://in-toto.io/Statement/v1" and
            statement["predicateType"] == "https://in-toto.io/attestation/release/v0.2" and
            predicate["repository"] == "anomalyco/opencode" and
            predicate["repositoryId"] == "975734319" and predicate["databaseId"] == "492599242"
            and predicate["tag"] == "v2.6.7")
    filename = f"opencode-desktop-linux-{arch}.deb"
    hashes = [s["digest"]["sha256"] for s in statement["subject"] if s.get("name") == filename]
    require(len(hashes) == 1 and re.fullmatch("[a-f0-9]{64}", hashes[0]))
    return Package("https://github.com/anomalyco/opencode/releases/download/v2.6.7/" + filename,
                   hashes[0], {"amd64": 158790296, "arm64": 147024052}[arch], "2.6.7")


def resolve(name, arch, work):
    if name == "opencode-desktop":
        return github_package(TRUST[name], arch, work)
    repo = APT[name][0] + "/dists/stable/"
    def get(item, limit):
        dest = work / item.split("/")[-1]
        metadata_download(repo + item, dest, limit)
        return dest.read_bytes()
    release = get("Release", 65536)
    check_release(TRUST[name], work, release, get("Release.gpg", 16384))
    index = get(f"main/binary-{arch}/Packages", 8 * 1024 * 1024)
    return apt_package(name, arch, release.decode(), index, datetime.datetime.now(datetime.timezone.utc))


def unpack(deb, dest, name, version, arch):
    """Only copy regular application files. Never install a package or run maintainer scripts."""
    package = "opencode" if name == "opencode-desktop" else name
    for key, expected in (("Package", package), ("Version", version), ("Architecture", arch)):
        actual = subprocess.check_output(["dpkg-deb", "-f", deb, key], timeout=10)
        require(actual.decode().strip() == expected, "软件包名称、版本或架构不符")
    prefix = "usr/share/opencode/" if name == "opencode-desktop" else f"usr/lib/{name}/"
    remaining = 3 * LIMIT
    with subprocess.Popen(["dpkg-deb", "--fsys-tarfile", deb], stdout=subprocess.PIPE) as proc:
        with tarfile.open(fileobj=proc.stdout, mode="r|", bufsize=256*1024) as archive:
            for entry in archive:
                path = entry.name.removeprefix("./")
                if entry.isdir() or not (path.startswith(prefix) or path in PROGRAMS[name]):
                    continue
                require(entry.isreg() and ".." not in Path(path).parts, "软件包包含不支持的文件")
                remaining -= entry.size
                require(remaining >= 0, "解包超过大小限制")
                target = dest / path
                target.parent.mkdir(parents=True, exist_ok=True)
                with archive.extractfile(entry) as src, target.open("xb") as out:
                    shutil.copyfileobj(src, out, 256*1024)
                    out.flush()
                    os.fchmod(out.fileno(), 0o755 if entry.mode & 0o111 else 0o644)
                    os.fsync(out.fileno())
        while proc.stdout.read(256 * 1024):
            pass
        require(proc.wait(timeout=15) == 0, "软件包解包失败")
    for program in PROGRAMS[name]:
        file = dest / program
        require(file.is_file() and os.access(file, os.X_OK), "软件包内缺少桌面程序")
        with file.open("rb") as stream:
            if program.endswith("/codex-launcher"):
                require(stream.read(9) == b"#!/bin/sh", "启动器格式不符")
                continue
            require(stream.read(4) == b"\x7fELF", "桌面程序格式不符")
        deps = subprocess.run(["ldd", file], capture_output=True, timeout=15)
        require(deps.returncode == 0 and b"not found" not in deps.stdout,
                "缺少来宾图形或运行库，安装未生效")
    (dest / "launch").symlink_to(PROGRAMS[name][0])


def sync_directory(path):
    fd = os.open(path, os.O_DIRECTORY | os.O_RDONLY)
    try:
        os.fsync(fd)
    finally:
        os.close(fd)


VERSION = r"[0-9]{1,10}\.[0-9]{1,10}\.[0-9]{1,10}"


def read_version(live):
    record = live / ".creance-version"
    info = record.lstat() if record.exists() else None
    require(info and stat.S_ISREG(info.st_mode) and info.st_uid == os.geteuid()
            and not info.st_mode & 0o022 and info.st_size <= 33,
            "无法确认受管版本，保留现有安装")
    version = record.read_bytes().decode("ascii", "replace")
    require(re.fullmatch(VERSION + r"\n", version), "安装记录无效，保留现有安装")
    return version[:-1]


def exchange(staged, live):
    # RENAME_EXCHANGE switches two non-empty directories in one syscall.
    # Unsupported filesystems must fail before the current tree is changed.
    swap = getattr(ctypes.CDLL(None, use_errno=True), "renameat2", None)
    require(swap is not None, "来宾暂不支持原子更新")
    at_fdcwd, rename_exchange = -100, 2
    if swap(at_fdcwd, os.fsencode(staged), at_fdcwd, os.fsencode(live), rename_exchange):
        raise Refused("无法原子切换应用，已保留原版本")


def publish(staged, live, update):
    if not update:
        require(not os.path.lexists(live), "已有安装目录，请检查后再试")
    for folder, _, _ in os.walk(staged, topdown=False):
        sync_directory(folder)
    if update:
        exchange(staged, live)
    else:
        os.rename(staged, live)
    try:
        sync_directory(live.parent)
        sync_directory(staged.parent)
    except OSError:
        # The published app may already be in use. Never undo the rename.
        raise Refused("应用已切换，落盘未确认，请重新检查") from None


def install(name, root, *, update=False):
    require(name in PROGRAMS, "不支持此桌面客户端")
    require(not update or name in APT, "此应用不支持在线更新")
    arch = architecture()
    live = root / name
    with (root / ".lock").open("a") as lock:
        try:
            fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            raise Refused("桌面安装仍在进行，请稍后检查") from None
        # SIGKILL or power loss can leave private staging, never a partial
        # live directory. Only a holder of this lock can own a transaction.
        for orphan in root.glob(".stage-*"):
            if not orphan.is_symlink() and orphan.is_dir():
                shutil.rmtree(orphan)
        if os.path.lexists(live):
            require(not live.is_symlink() and live.is_dir() and
                    (live / "launch").is_symlink() and os.readlink(live / "launch") == PROGRAMS[name][0]
                    and all(not (live / p).is_symlink() and (live / p).is_file() and
                        os.access(live / p, os.X_OK) for p in PROGRAMS[name]),
                    "已有目录不完整，已保留原文件")
            if not update:
                return
            before = read_version(live)
        else:
            require(not update, "应用尚未安装，无法更新")
        if name == "opencode-desktop":
            # The native window backend loads XKB dynamically, outside ldd.
            try:
                ctypes.CDLL("libxkbcommon-x11.so.0")
            except OSError:
                raise Refused("来宾缺少 X11 键盘运行库 libxkbcommon-x11-0") from None
        with tempfile.TemporaryDirectory(dir=root, prefix=".stage-", ignore_cleanup_errors=True) as temp:
            work = Path(temp)
            deadline = time.monotonic() + DOWNLOAD_SECONDS
            pkg = resolve(name, arch, work)
            if update:
                current = tuple(map(int, before.split(".")))
                latest = tuple(map(int, pkg.version.split(".")))
                require(latest >= current, "签名版本较旧，拒绝降级")
                if latest == current:
                    return before, before
            cache = resume_directory(root, name, arch, pkg)
            deb = work / "desktop.deb"
            assemble_package(pkg, deb, cache, deadline)
            with deb.open("rb") as binary:
                if (deb.stat().st_size != pkg.size or
                        hashlib.file_digest(binary, "sha256").hexdigest() != pkg.digest):
                    shutil.rmtree(cache)
                    raise Refused("下载包摘要与签名记录不一致，已清除本次下载")
            staged = work / "app"
            staged.mkdir()
            unpack(deb, staged, name, pkg.version, arch)
            # The receipt is owned by the installer, alongside the verified
            # program and outside the directories imported from the package.
            with (staged / ".creance-version").open("xb") as record:
                os.fchmod(record.fileno(), 0o644)
                record.write((pkg.version + "\n").encode("ascii"))
                record.flush()
                os.fsync(record.fileno())
            deb.unlink()
            publish(staged, live, update)
            # Keep recoverable bytes until the rename and directory sync succeed.
            # Cleanup failure must not turn a committed install into a retry.
            shutil.rmtree(cache, ignore_errors=True)
            if update:
                return before, read_version(live)


def serve():
    with socket.socket(fileno=0) as connection:
        connection.settimeout(5)
        try:
            request = connection.makefile("rb").readline(64)
            require(request.endswith(b"\n"), "请求不完整")
            command = request[:-1].decode("ascii")
            if command.startswith("update "):
                name = command[7:]
                before, after = install(name, ROOT, update=True)
                reply = f"updated {name} {before} {after}"
            else:
                install(command, ROOT)
                reply = f"ready {command}"
        except Refused as error:
            reply = str(error)
        except (OSError, ValueError, TypeError, tarfile.TarError, subprocess.SubprocessError):
            reply = "安装未确认，请检查来宾组件、磁盘空间和网络"
        connection.sendall((reply + "\n").encode())


if __name__ == "__main__":
    serve()
