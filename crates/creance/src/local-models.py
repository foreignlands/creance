"""Run only inside the guest as its unprivileged user, embedded in the SSH script."""
import fcntl
import hashlib
import http.client
import json
import os
from pathlib import Path
import socket
import stat
import subprocess
import sys
import tempfile
import time

HOST, PORT = "127.0.0.1", 11439


def runtime(root):
    for path in (root / "runtime/bin/ollama", Path("/usr/bin/ollama"), Path("/usr/local/bin/ollama")):
        if path.is_file() and os.access(path, os.X_OK):
            return path
    return None


def installed(root, name, digest):
    library = root / "library"
    path = library / "manifests/registry.ollama.ai/library" / name.replace(":", "/")
    try:
        with path.open("rb") as stream:
            local = stream.read(65537)
        if len(local) > 65536:
            return False
        if hashlib.sha256(local).hexdigest() == digest:
            manifest = json.loads(local)
        else:
            # Ollama 0.40.26 keeps the registry manifest as a final blob.
            # Rebuild the *only* accepted wrapper from pinned bytes. Never
            # trust paths, sizes or additional layers from an unverified file.
            with (library / "blobs" / ("sha256-" + digest)).open("rb") as stream:
                original = stream.read(65537)
            if len(original) > 65536 or hashlib.sha256(original).hexdigest() != digest:
                return False
            manifest = json.loads(original)
            manifest["layers"].append({
                "mediaType": "application/vnd.docker.distribution.manifest.v2+json",
                "digest": "sha256:" + digest,
                "size": len(original),
            })
            if json.dumps(manifest, separators=(",", ":")).encode() != local:
                return False
        return all((library / "blobs" / layer["digest"].replace(":", "-")).stat().st_size == layer["size"]
                   for layer in [manifest["config"], *manifest["layers"]])
    except OSError:
        return False


def request(path, payload=None, timeout=4):
    # No environment proxy, redirects or caller-selected hosts.
    conn = http.client.HTTPConnection(HOST, PORT, timeout=timeout)
    try:
        conn.request("GET" if payload is None else "POST", path,
                     None if payload is None else json.dumps(payload), {"Content-Type": "application/json"})
        response = conn.getresponse()
        if response.status != 200:
            raise RuntimeError("service")
        value = json.loads(response.read(1 << 20))
        if not isinstance(value, dict) or "error" in value:
            raise RuntimeError("service")
        return value
    finally:
        conn.close()


def owned(root, binary):
    # A successful HTTP probe alone could be an unrelated user service.
    try:
        proc = Path("/proc") / str(int((root / "server.pid").read_text()))
        if not (proc / "exe").samefile(binary):
            return False
        expected = os.fsencode("OLLAMA_MODELS=" + str(root / "library"))
        if expected not in (proc / "environ").read_bytes().split(b"\0"):
            return False
        with open("/proc/net/tcp", encoding="ascii") as table:
            sockets = {"socket:[" + row[9] + "]" for row in map(str.split, table)
                       if row[1] == f"0100007F:{PORT:04X}" and row[3] == "0A"}
        for fd in (proc / "fd").iterdir():
            try:
                if os.readlink(fd) in sockets:
                    return True
            except FileNotFoundError:
                continue
    except (OSError, ValueError):
        pass
    return False


def publish(path, text):
    if path.is_symlink():
        raise RuntimeError("profile")
    with tempfile.NamedTemporaryFile(dir=path.parent, mode="w", delete=False) as f:
        try:
            f.write(text)
            f.flush()
            os.fsync(f.fileno())
            os.replace(f.name, path)
        finally:
            Path(f.name).unlink(missing_ok=True)


def server(root, start):
    binary = runtime(root)
    if not binary:
        return False
    if owned(root, binary):
        return True
    if not start:
        return False
    with socket.socket() as probe:
        probe.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
        probe.bind((HOST, PORT))
    home = root / "daemon"
    home.mkdir(exist_ok=True)
    library = root / "library"
    env = dict(HOME=str(home), PATH="/usr/bin:/bin", OLLAMA_HOST=f"{HOST}:{PORT}",
               OLLAMA_MODELS=str(library), OLLAMA_NO_CLOUD="1",
               OLLAMA_CONTEXT_LENGTH="8192", OLLAMA_NUM_PARALLEL="1",
               OLLAMA_KEEP_ALIVE="5m", OLLAMA_MAX_LOADED_MODELS="1")
    # Ollama prunes stale partial layers on startup. Protect interrupted pulls
    # for this process only, leaving normal cleanup enabled on clean starts.
    if any((library / "blobs").glob("sha256-*-partial*")):
        env["OLLAMA_NOPRUNE"] = "1"
    child = subprocess.Popen([binary, "serve"], env=env, start_new_session=True,
                             stdin=subprocess.DEVNULL, stdout=subprocess.DEVNULL, stderr=subprocess.DEVNULL)
    try:
        publish(root / "server.pid", str(child.pid))
        for _ in range(100):
            if child.poll() is not None:
                return False
            if owned(root, binary):
                return True
            time.sleep(.1)
        return False
    finally:
        if child.poll() is None and not owned(root, binary):
            child.terminate()


def profile(root, name, template, port):
    folder = root / "profiles" / name / ".config/opencode"
    folder.mkdir(parents=True, exist_ok=True)
    config = folder / "opencode.json"
    provider = template["providers"]["local"]
    provider["settings"]["baseURL"] = f"http://{HOST}:{PORT}/v1"
    provider["models"]["coder"]["modelID"] = name
    if config.is_symlink() or (folder / "opencode.jsonc").exists():
        raise RuntimeError("profile")
    # OpenCode 2.6.7 adds its own password to this file. Never replace it,
    # or touch the live registration under .local/state.
    service = folder / "service.json"
    if service.is_symlink():
        raise RuntimeError("profile")
    if service.exists():
        settings = json.loads(service.read_bytes())
        if (not isinstance(settings, dict) or settings.get("port") != port
                or settings.get("hostname", HOST) != HOST
                or settings.keys() - {"port", "hostname", "password"}):
            raise RuntimeError("profile")
    else:
        publish(service, json.dumps({"hostname": HOST, "port": port}))
    if config.exists():
        try:
            existing = json.loads(config.read_bytes())
        except ValueError as error:
            raise RuntimeError("profile") from error
        if existing != template:
            raise RuntimeError("profile")
    else:
        publish(config, json.dumps(template))


def manage(root, action, name, catalog, template):
    selection = root / "selected"
    restoring = action == "select" and not name
    selected = selection.read_text() if not restoring and selection.exists() else ""
    if action == "launch":
        name = selected
    if (name and name not in catalog) or (action in ("install", "launch") and not name):
        raise RuntimeError("invalid")
    if name and action != "install" and not installed(root, name, catalog[name][0]):
        raise RuntimeError("missing")
    live = server(root, bool(name))
    if name and not live:
        raise RuntimeError("missing")
    if action == "install" and not installed(root, name, catalog[name][0]):
        result = request("/api/pull", {"model": name, "stream": False}, timeout=6 * 3600)
        if result.get("status") != "success" or not installed(root, name, catalog[name][0]):
            raise RuntimeError("download")
    if action == "select" and name:
        result = request("/api/generate", {"model": name, "stream": False, "keep_alive": "5m"}, timeout=95)
        if result.get("done") is not True or result.get("done_reason") != "load":
            raise RuntimeError("warmup")
    if action == "launch":
        profile(root, name, template, catalog[name][1])
        return name
    present = [m for m in catalog if installed(root, m, catalog[m][0])]
    loaded = {}
    if restoring:
        # Recovery is a local operation even when Ollama is unresponsive.
        loaded = dict.fromkeys(present) if live else {}
        selection.unlink(missing_ok=True)
    elif live:
        try:
            for entry in request("/api/ps")["models"]:
                model = entry.get("name")
                if model in present and entry.get("digest") == catalog[model][0]:
                    loaded[model] = entry.get("size_vram")
        except (RuntimeError, OSError, http.client.HTTPException, ValueError, KeyError, TypeError, AttributeError):
            if action == "select":
                raise
            loaded = dict.fromkeys(present)
    if action == "select" and name:
        if name not in loaded:
            raise RuntimeError("warmup")
        profile(root, name, template, catalog[name][1])
        publish(selection, name)
        selected = name
    available = bool(runtime(root))
    cached = 0
    if not available:
        try:
            part = (root / ".ollama-0.40.26-amd64.tar.zst.part").lstat()
            if stat.S_ISREG(part.st_mode):
                cached = part.st_size // (1024 * 1024)
        except OSError:
            pass
    return dict(runtime=available, runtime_cached_mib=cached, selected=selected,
                installed=present, loaded=loaded)


def main(action, name, catalog, template):
    root = Path.home() / ".local/share/creance/models"
    os.umask(0o077)
    if root.is_symlink():
        sys.exit(45)
    # The installer already holds this lock across runtime provisioning.
    if action not in ("status", "install"):
        root.mkdir(parents=True, exist_ok=True)
        fd = os.open(root, os.O_RDONLY | os.O_DIRECTORY)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
        except BlockingIOError:
            sys.exit(41)
    try:
        value = manage(root, action, name, json.loads(catalog), json.loads(template))
        print(value if action == "launch" else json.dumps(value))
    except (ValueError, PermissionError):
        sys.exit(45)
    except (RuntimeError, OSError, http.client.HTTPException, KeyError, TypeError) as error:
        if str(error) == "profile":
            sys.exit(45)
        sys.exit(43 if action == "install" else 44)


if __name__ == "__main__":
    main(*sys.argv[1:])
