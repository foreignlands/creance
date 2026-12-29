"""One task on private Linux CUDA. stdin/stdout are the authenticated SSH pipes.
Only the final, bounded receipt (or a fixed error code) goes to the parent on stderr.
"""
import ctypes
import fcntl
import hashlib
import http.client
import json
import os
import re
from pathlib import Path
import shutil
import signal
import socket
import stat
import subprocess
import sys
import tempfile
import time

WEIGHT = "2bada8a7450677000f678be90653b85d364de7db25eb5ea54136ada5f3933730"
WEIGHT_SIZE = 4683073952  # registry.ollama.ai/v2/library/qwen2.5/manifests/7b-instruct
SYSTEM_LIBS = (Path("/usr/local/lib/ollama"), Path("/usr/lib/ollama"))
ARCHIVE = ".ollama-0.40.26-amd64.tar.zst.part"
ARCHIVE_SIZE = 1757318934
TOOLS = {"read", "edit", "write"}


def gpu():
    # Never sum capacity across adapters. Pin the selected UUID in the
    # transient worker only, and keep hardware identifiers out of receipts.
    try:
        info = subprocess.run(["/usr/bin/nvidia-smi", "--query-gpu=uuid,memory.total,memory.free",
                               "--format=csv,noheader,nounits"], capture_output=True, text=True, timeout=5)
    except (OSError, subprocess.TimeoutExpired):
        return "", 0, 0
    best = "", 0, 0
    if info.returncode == 0:
        for line in info.stdout.splitlines():
            fields = [v.strip() for v in line.split(",")]
            if len(fields) != 3 or not fields[0].startswith("GPU-") or not all(v.isdecimal() for v in fields[1:]):
                continue
            total, free = map(int, fields[1:])
            if 0 <= free <= total and (free, total) > (best[2], best[1]):
                best = fields[0], total, free
    return best


def private_root(create):
    path = Path.home()
    # A 0700 ancestor already prevents traversal. Ubuntu commonly creates
    # intermediate folders as 0775 under a private home (umask 0002).
    protected = not path.stat().st_mode & 0o011
    for component in (".local", "share", "creance", "gpu"):
        path /= component
        if path.is_symlink():
            raise OSError("storage")
        if create:
            path.mkdir(mode=0o700, exist_ok=True)
        if path.exists():
            st = path.stat()
            if (not stat.S_ISDIR(st.st_mode) or st.st_uid != os.getuid()
                    or (not protected and st.st_mode & 0o022)):
                raise OSError("storage")
            protected = protected or not st.st_mode & 0o011
    if path.exists() and path.stat().st_mode & 0o077:
        raise OSError("storage")
    return path


def readable_root():
    # Bad permissions on the download path must not prevent verified
    # read-only use of a system runtime. Never load code from that tree.
    try:
        return private_root(False)
    except OSError:
        return None


def backend_path(root):
    libs = [] if root is None else [root / "runtime/lib/ollama", Path.home() / ".local/lib/ollama/lib/ollama"]
    for lib in (*libs, *SYSTEM_LIBS):
        if not (lib / "llama-server").is_file() or not os.access(lib / "llama-server", os.X_OK):
            continue
        for variant in ("cuda_v13", "cuda_v12"):
            backend = lib / variant
            if (backend / "libggml-cuda.so").is_file():
                return backend
    return None


def weight_matches(path, st, verify):
    if not stat.S_ISREG(st.st_mode) or st.st_size != WEIGHT_SIZE:
        return False
    if not verify:
        return True
    fd = os.open(path, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK)
    with os.fdopen(fd, "rb") as stream:
        if not os.path.samestat(st, os.fstat(fd)):
            raise OSError("storage")
        digest = hashlib.file_digest(stream, "sha256").hexdigest()
        after = path.lstat()
        if (not os.path.samestat(st, after) or st.st_size != after.st_size
                or st.st_mtime_ns != after.st_mtime_ns or st.st_ctime_ns != after.st_ctime_ns):
            raise OSError("storage")
    return digest == WEIGHT


def weight_path(root, verify):
    for folder in (root, Path.home() / ".ollama/models/blobs"):
        if folder is None:
            continue
        path = folder / ("sha256-" + WEIGHT)
        try:
            if weight_matches(path, path.lstat(), verify):
                return path
        except OSError:
            continue
    return None


def partial_size(path, limit):
    try:
        st = path.lstat()
    except FileNotFoundError:
        return 0
    if (not stat.S_ISREG(st.st_mode) or st.st_nlink != 1 or st.st_uid != os.getuid()
            or st.st_size > limit):
        raise OSError("storage")
    return st.st_size


def review_weight():
    # Explicit, read-only review. No fallback to personal Ollama weights.
    if sys.version_info < (3, 11):
        return {"error": "python"}
    fd = None
    try:
        root = private_root(False)
        if not root.exists():
            return "missing"
        fd = os.open(root, os.O_DIRECTORY | os.O_NOFOLLOW)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            return {"error": "busy"}
        path = root / ("sha256-" + WEIGHT)
        try:
            st = path.lstat()
        except FileNotFoundError:
            part = root / (path.name + ".part")
            return "partial" if partial_size(part, WEIGHT_SIZE) else "missing"
        if not stat.S_ISREG(st.st_mode) or st.st_nlink != 1 or st.st_uid != os.getuid():
            raise OSError("storage")
        return "verified" if weight_matches(path, st, True) else "mismatch"
    except OSError:
        return {"error": "storage"}
    finally:
        if fd is not None:
            os.close(fd)


def install_weight(part, final, route):
    # Only this invocation may use the user's chosen HTTP CONNECT port.
    # --noproxy "" keeps all redirects on it even if NO_PROXY is present.
    network = (["--noproxy", "*"] if route == "direct" else
               ["--proxy", "http://127.0.0.1:" + route, "--noproxy", ""])
    size = partial_size(part, WEIGHT_SIZE)
    if size < WEIGHT_SIZE:
        result = subprocess.run([
            "/usr/bin/curl", "-q", *network, "-fsL", "--proto", "=https",
            "--proto-redir", "=https", "--max-redirs", "5", "--connect-timeout", "25",
            "--speed-limit", "1024", "--speed-time", "90", "--max-time", "9000",
            "--retry", "2", "--max-filesize", str(WEIGHT_SIZE), "-C", "-", "-o", str(part),
            "https://registry.ollama.ai/v2/library/qwen2.5/blobs/sha256:" + WEIGHT,
        ], stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
        if result.returncode:
            if result.returncode == 33 and size:
                part.unlink()  # CDN rejected the range. Next attempt starts clean.
            return False
    if partial_size(part, WEIGHT_SIZE) < WEIGHT_SIZE:
        return False
    if not weight_matches(part, part.lstat(), True):
        part.unlink()
        return False
    os.link(part, final, follow_symlinks=False)  # exclusive publication
    part.unlink()
    return True


def setup(action, installer=None, route=None):
    if sys.version_info < (3, 11):  # file_digest is required even after a successful download
        return {"error": "python"}
    installing = action == "install"
    if installing and route != "direct":
        if not isinstance(route, str) or not re.fullmatch(r"[1-9][0-9]{0,4}", route) or int(route) > 65535:
            return {"error": "route"}
    _, total, free = gpu()
    if installing and not total:
        return {"error": "gpu"}
    fd = None
    try:
        root = private_root(True) if installing else readable_root()
        busy = False
        if root is not None and root.exists():
            fd = os.open(root, os.O_DIRECTORY | os.O_NOFOLLOW)
            try:
                fcntl.flock(fd, (fcntl.LOCK_EX if installing else fcntl.LOCK_SH) | fcntl.LOCK_NB)
            except BlockingIOError:
                if installing:
                    return {"error": "busy"}
                busy = True
        runtime = backend_path(root) is not None
        weight = weight_path(root, installing) is not None
        if root is None:
            if not (runtime and weight):
                return {"error": "storage"}
            return dict(total_mib=total, free_mib=free, runtime=True, weight=True, busy=False, cached_mib=0)
        final = root / ("sha256-" + WEIGHT)
        part = root / (final.name + ".part")
        archive_bytes = 0 if runtime else partial_size(root / ARCHIVE, ARCHIVE_SIZE)
        model_bytes = 0 if weight else partial_size(part, WEIGHT_SIZE)
        if installing:
            if (not weight and os.path.lexists(final)) or (not runtime and os.path.lexists(root / "runtime")):
                return {"error": "storage"}
            required = 0 if weight else WEIGHT_SIZE - model_bytes
            if not runtime:
                required += ARCHIVE_SIZE - archive_bytes + 3 * (1 << 30)
            if required > shutil.disk_usage(root).free:
                return {"error": "space"}
            if not runtime:
                # Rust supplies the same fixed, embedded Linux installer as
                # for the guest. No user-controlled shell or download URL.
                script = "set -euo pipefail\nroot=$1\n" + installer + '\ninstall_local_runtime "$2"\n'
                result = subprocess.run(["/bin/bash", "--norc", "-c", script, "creance", str(root), route],
                                        stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
                if result.returncode or not backend_path(root):
                    return {"error": "runtime"}
            if not weight and not install_weight(part, final, route):
                return {"error": "download"}
            runtime = backend_path(root) is not None
            weight = weight_path(root, False) is not None
            if not runtime or not weight:
                return {"error": "storage"}
            archive_bytes = model_bytes = 0
        return dict(total_mib=total, free_mib=free, runtime=runtime, weight=weight,
                    busy=busy, cached_mib=(archive_bytes + model_bytes) >> 20)
    except OSError:
        return {"error": "storage"}
    finally:
        if fd is not None:
            os.close(fd)


def require(ok):
    if not ok:
        raise ValueError("invalid protocol")


def payload(request, targets=1):
    require(type(request) is dict and set(request) == {"messages", "tools"})
    messages, tools = request["messages"], request["tools"]
    require(type(messages) is list and 0 < len(messages) <= 64)
    for msg in messages:
        require(type(msg) is dict and set(msg) <= {"role", "content", "tool_calls", "tool_call_id", "name"})
        require(msg.get("role") in ("user", "assistant", "tool", "system"))
        require(isinstance(msg.get("content", ""), (str, type(None))))
        for call in msg.get("tool_calls", []):
            require(call["function"]["name"] in TOOLS and type(call["function"]["arguments"]) is str)
    require(type(tools) is list and len(tools) <= 3)
    for tool in tools:
        require(tool.get("type") == "function" and tool["function"]["name"] in TOOLS)
    body = dict(model="local", messages=messages, temperature=0, max_tokens=1536, stream=True)
    # This only bounds repeated model calls. The guest still checks real tool events.
    completed = set()
    for msg in messages:
        if msg["role"] == "tool":
            match = re.match(r"(?:Edited |Wrote file successfully: )([A-Za-z0-9_-]+[.]py)(?: |$)",
                             msg.get("content") or "")
            if match:
                completed.add(match[1])
    if len(completed) < targets:
        body["tools"] = tools
    return body


def clean_sse(raw):
    result = []
    for line in raw.splitlines():
        if not line:
            continue
        require(line.startswith(b"data: "))
        if line == b"data: [DONE]":
            require(result)
            return "".join(result) + "data: [DONE]\n\n"
        event = json.loads(line[6:])
        require("error" not in event and type(event["choices"]) is list)
        safe = {k: event[k] for k in ("id", "choices", "object", "created", "usage") if k in event}
        result.append("data: " + json.dumps(dict(safe, model="local")) + "\n\n")
    raise ValueError("incomplete generation")


def vram(pid, report):
    for line in report.splitlines():
        key, _, mib = line.partition(",")
        if key.strip() == str(pid) and mib.strip().isdigit() and int(mib) >= 4096:
            return int(mib)
    return 0


class LocalConnection(http.client.HTTPConnection):
    def connect(self):
        self.sock = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
        self.sock.settimeout(self.timeout)
        self.sock.connect(self.host)


def infer(path, body):
    conn = LocalConnection(path, timeout=60)
    try:
        conn.request("POST", "/v1/chat/completions", json.dumps(body),
                     {"Content-Type": "application/json"})
        response = conn.getresponse()
        require(response.status == 200)
        wire = response.read(2_097_153)
        require(len(wire) <= 2_097_152)
        return clean_sse(wire)
    finally:
        conn.close()


def receive():
    line = sys.stdin.buffer.readline(262145)
    require(line.endswith(b"\n") and len(line) <= 262144)
    return json.loads(line)


def parent_guard(parent):
    # Kill the transient worker even when its parent crashes.
    if ctypes.CDLL(None).prctl(1, signal.SIGKILL, 0, 0, 0) != 0 or os.getppid() != parent:
        os._exit(1)


def run(tmp):
    first = receive()
    if first in ({"error": "source"}, {"error": "cli"}):
        return first
    targets = first["targets"]
    require(type(targets) is int and 1 <= targets <= 4)
    budget = 3 + 2 * targets
    root = readable_root()
    backend = backend_path(root)
    weight = weight_path(root, True)
    if not backend or not weight:
        return {"error": "runtime"}
    device, _, _ = gpu()
    if not device:
        return {"error": "gpu"}
    path = tmp + "/private.sock"
    parent = os.getpid()
    env = dict(HOME=tmp, PATH="/usr/bin:/bin", CUDA_VISIBLE_DEVICES=device,
               LD_LIBRARY_PATH=f"{backend.parent}:{backend}",
               GGML_BACKEND_PATH=str(backend / "libggml-cuda.so"))
    with subprocess.Popen([backend.parent / "llama-server", "-m", weight, "--alias", "local",
                           "--ctx-size", "12288", "-ngl", "99", "--parallel", "1", "--host", path,
                           "--no-webui", "--jinja"], cwd=tmp, env=env, stdin=subprocess.DEVNULL,
                          stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL,
                          preexec_fn=lambda: parent_guard(parent)) as worker:
        try:
            for _ in range(150):
                if worker.poll() is not None:
                    return {"error": "gpu"}
                conn = LocalConnection(path, timeout=2)
                try:
                    conn.request("GET", "/health")
                    if conn.getresponse().status == 200:
                        break
                except OSError:
                    pass
                finally:
                    conn.close()
                time.sleep(0.2)
            else:
                return {"error": "gpu"}
            report = subprocess.run(["/usr/bin/nvidia-smi", "--query-compute-apps=pid,used_gpu_memory",
                                     "--format=csv,noheader,nounits"], capture_output=True, text=True, timeout=5)
            used = vram(worker.pid, report.stdout)
            if not used or report.returncode:
                return {"error": "gpu"}
            print('{"start":true}', flush=True)
            for count in range(budget + 1):
                message = receive()
                if message == {"error": "edit"}:
                    return message
                if count and set(message) == {"folder", "changes", "edits"}:
                    return dict(message, gpu_mib=used)
                require(count < budget)
                reply = infer(path, payload(message, targets))
                print(json.dumps(dict(sse=reply)), flush=True)
            return {"error": "edit"}
        finally:
            if worker.poll() is None:
                worker.kill()


class Deadline(Exception):
    pass


def expire(*_):
    raise Deadline()


if __name__ == "__main__":
    if len(sys.argv) > 1:
        os.umask(0o077)
        if sys.argv[1:] == ["verify"]:
            result = review_weight()
        elif sys.argv[1:] == ["status"] or (len(sys.argv) == 4 and sys.argv[1] == "install"):
            result = setup(*sys.argv[1:])
        else:
            sys.exit(2)
        print(json.dumps(result))
        sys.exit(int(isinstance(result, dict) and "error" in result))
    signal.signal(signal.SIGALRM, expire)
    signal.alarm(240)
    try:
        with tempfile.TemporaryDirectory(dir="/tmp") as folder:
            receipt = run(folder)
    except Exception:
        receipt = {"error": "inference"}
    print(json.dumps(receipt, ensure_ascii=False), file=sys.stderr)
