"""Guest-only OpenCode task. The parent controls the model and the lifetime of the pipe."""
import ast
import difflib
import hashlib
from http.server import BaseHTTPRequestHandler, HTTPServer
import json
import os
from pathlib import Path
import re
import secrets
import signal
import stat
import subprocess
import sys
import tempfile


def emit(message):
    print(json.dumps(message, ensure_ascii=False), flush=True)


def read_file(directory, name):
    fd = os.open(name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK, dir_fd=directory)
    with os.fdopen(fd, "rb") as f:
        st = os.fstat(fd)
        if not stat.S_ISREG(st.st_mode) or st.st_nlink != 1 or st.st_size > 8192:
            raise ValueError()
        data = f.read(8193)
        if len(data) > 8192 or b"\0" in data:
            raise ValueError()
        return data.decode("utf-8")


def valid_name(name):
    return isinstance(name, str) and re.fullmatch(r"[A-Za-z0-9][A-Za-z0-9_-]{0,60}\.py", name)


def exclusive_write(directory, name, content):
    fd = os.open(name, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600, dir_fd=directory)
    try:
        with os.fdopen(fd, "wb") as out:
            out.write(content.encode())
            out.flush()
            os.fsync(out.fileno())
    except BaseException:
        # O_EXCL succeeded above. Never clean up a pre-existing file on collision.
        os.unlink(name, dir_fd=directory)
        raise


def digest(text):
    return hashlib.sha256(text.encode()).hexdigest()


def adopt(directory, task):
    match = re.fullmatch(r"~/Creance/proposal-([0-9a-f]{24})", task["folder"])
    name = task["name"]
    if not match or not valid_name(name):
        raise ValueError()
    source = os.open("proposal-" + match[1], os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=directory)
    try:
        text = read_file(source, name)
    finally:
        os.close(source)
    if digest(text) != task["sha256"]:
        raise ValueError()
    target = "accepted-" + match[1] + "-" + name
    stage = ".copy-" + secrets.token_hex(12)
    exclusive_write(directory, stage, text)
    try:
        os.link(stage, target, src_dir_fd=directory, dst_dir_fd=directory, follow_symlinks=False)
    finally:
        os.unlink(stage, dir_fd=directory)
    return {"file": "~/Creance/" + target}


def publish(directory, changes, outputs):
    # Keep unverified and partially written sets out of the visible proposal directory.
    folder = "proposal-" + secrets.token_hex(12)
    stage = "." + folder
    os.mkdir(stage, 0o700, dir_fd=directory)
    fd = os.open(stage, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW, dir_fd=directory)
    try:
        for item in changes:
            exclusive_write(fd, item["name"], outputs[item["name"]])
        os.rename(stage, folder, src_dir_fd=directory, dst_dir_fd=directory)
    except BaseException:
        for path in os.listdir(fd):
            os.unlink(path, dir_fd=fd)
        os.rmdir(stage, dir_fd=directory)
        raise
    finally:
        os.close(fd)
    return "~/Creance/" + folder


def review(work, original, edited):
    if set(p.name for p in work.iterdir()) != set(original):
        raise ValueError()
    outputs, changes = {}, []
    for name, before in original.items():
        after = read_file(None, work / name)
        if after.strip() == before.strip():
            continue
        if name not in edited or not ast.parse(after).body:
            raise ValueError()
        compile(after, name, "exec", dont_inherit=True)
        diff = difflib.unified_diff(before.splitlines(keepends=True), after.splitlines(keepends=True),
                                    "a/" + name, "b/" + name)
        preview = "".join(line if line.endswith("\n") else line + "\n\\ No newline at end of file\n"
                          for line in diff)
        if not preview:
            raise ValueError()
        outputs[name] = after
        changes.append({"name": name, "sha256": digest(after), "diff": preview})
    if not changes:
        raise ValueError()
    return changes, outputs


class Relay(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def do_POST(self):
        try:
            if self.headers.get("X-Creance-Task") != self.server.token:
                self.send_error(403)
                return
            size = int(self.headers.get("Content-Length", "0"))
            if self.path != "/v1/chat/completions" or not 0 < size <= 1 << 20 or self.server.turns >= self.server.budget:
                raise ValueError()
            body = json.loads(self.rfile.read(size))
            tools = [tool for tool in body.get("tools", []) if tool["type"] == "function"
                     and tool["function"]["name"] in ("read", "edit", "write")]
            self.server.turns += 1
            emit({"messages": body["messages"], "tools": tools})
            sse = json.loads(sys.stdin.readline(2 << 20))["sse"].encode()
            self.send_response(200)
            self.send_header("Content-Type", "text/event-stream")
            self.send_header("Content-Length", str(len(sse)))
            self.end_headers()
            self.wfile.write(sse)
        except Exception:
            self.server.failed = True


def config(port, token, names):
    permissions = [{"action": "*", "resource": "*", "effect": "deny"}]
    permissions.extend({"action": action, "resource": name, "effect": "allow"}
                       for name in names for action in ("read", "edit"))
    agent = {"mode": "primary", "description": "Python file editor", "permissions": permissions,
             "system": "Use file tools to implement the task only in the listed Python files. "
                       "Use relative paths. Do not run code. Stop when the requested changes are complete."}
    model = {"modelID": "qwen2.5:7b-instruct", "limit": {"context": 12288, "output": 1536},
             "capabilities": {"tools": True, "input": ["text"], "output": ["text"],
                              "reasoning": {"supported": False}}}
    provider = {"name": "Local", "package": "@opencode/ai/providers/openai-compatible",
                "headers": {"X-Creance-Task": token},
                "settings": {"baseURL": f"http://127.0.0.1:{port}/v1"}, "models": {"coder": model}}
    return {"share": "disabled", "autoupdate": False, "compaction": {"auto": False},
            "providers": {"local": provider}, "model": "local/coder", "default_agent": "coder",
            "agents": {"coder": agent, "title": {"disabled": True}, "summary": {"disabled": True},
                       "compaction": {"disabled": True}}}


def run(cli, env, work, relay, prompt):
    args = [cli, "run", "--format", "json", "--standalone", "--title", "Creance"]
    with tempfile.TemporaryFile() as log, tempfile.TemporaryFile() as task:
        task.write(prompt.encode())
        task.seek(0)
        proc = subprocess.Popen(args, env=env, cwd=work, stdin=task, stdout=log,
                                stderr=subprocess.DEVNULL, start_new_session=True)
        try:
            while proc.poll() is None:
                relay.handle_request()
                if relay.failed:
                    raise ValueError()
            if proc.returncode or not relay.turns:
                raise ValueError()
        finally:
            if proc.poll() is None:
                os.killpg(proc.pid, signal.SIGKILL)
                proc.wait()
        log.seek(0)
        edited = []
        for line in log:
            event = json.loads(line)
            if event["type"] == "error":
                raise ValueError()
            if event["type"] != "tool_use":
                continue
            part = event["part"]
            if part["tool"] in ("write", "edit") and part["state"]["status"] == "completed":
                path = (work / part["state"]["input"]["path"]).resolve()
                if path.parent != work:
                    raise ValueError()
                edited.append(path.name)
        return edited


class Deadline(BaseException):
    pass


def expired(*_):
    raise Deadline()


def main():
    os.umask(0o077)
    signal.signal(signal.SIGALRM, expired)
    signal.alarm(180)
    error = "source"
    directory = None
    try:
        task = json.loads(os.environ.pop("CREANCE_TASK"))
        folder = Path.home() / "Creance"
        if sys.argv[1:] == ["adopt"]:
            directory = os.open(folder, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
            return adopt(directory, task)
        names, prompt = task["files"], task["task"]
        if (not isinstance(prompt, str) or not prompt.strip() or len(prompt) > 1500
                or type(names) is not list or len(names) > 4 or len(set(names)) != len(names)
                or not all(valid_name(name) for name in names)):
            raise ValueError()
        if not names:
            folder.mkdir(exist_ok=True)
        directory = os.open(folder, os.O_RDONLY | os.O_DIRECTORY | os.O_NOFOLLOW)
        original = {name: read_file(directory, name) for name in names} or {"solution.py": ""}
        if sum(len(text.encode()) for text in original.values()) > 16384:
            raise ValueError()
        error = "cli"
        cli = Path.home() / ".opencode/bin/opencode"
        with tempfile.TemporaryDirectory(dir="/tmp") as tmp, HTTPServer(("127.0.0.1", 0), Relay) as relay:
            relay.turns, relay.failed, relay.timeout = 0, False, .1
            home, work = Path(tmp) / "home", Path(tmp) / "work"
            work.mkdir()
            for name in names:
                (work / name).write_bytes(original[name].encode())
            settings = home / ".config/opencode/opencode.json"
            settings.parent.mkdir(parents=True)
            relay.budget = 3 + 2 * len(original)
            relay.token = secrets.token_hex(24)
            settings.write_text(json.dumps(config(relay.server_port, relay.token, original)))
            env = dict(HOME=str(home), PATH="/usr/bin:/bin", LC_ALL="C.UTF-8", DO_NOT_TRACK="1",
                       OPENCODE_DISABLE_FREE_MODELS="1", OPENCODE_DISABLE_MODELS_FETCH="1",
                       OPENCODE_CONFIG_PROJECT_DISABLE="1", OPENCODE_DISABLE_CLAUDE_CODE="1",
                       OPENCODE_DISABLE_AUTOUPDATE="1", OPENCODE_DISABLE_SHARE="1",
                       OPENCODE_DISABLE_DEFAULT_PLUGINS="1", OPENCODE_DISABLE_LSP_DOWNLOAD="1")
            version = subprocess.run([cli, "--version"], cwd=work, env=env, stdin=subprocess.DEVNULL,
                                     capture_output=True, timeout=15, check=True)
            if version.stdout.strip() != b"opencode v2.6.7":
                raise ValueError()
            emit({"targets": len(original)})
            error = "edit"
            if json.loads(sys.stdin.readline(256)).get("start") is not True:
                raise ValueError()
            instructions = ("Use read and edit on these files: " + ", ".join(names) + ". "
                            if names else "Create solution.py using write. ")
            edited = run(cli, env, work, relay, instructions + prompt)
            changes, outputs = review(work, original, edited)
        return {"folder": publish(directory, changes, outputs), "changes": changes, "edits": len(edited)}
    except (Deadline, Exception):
        return {"error": error}
    finally:
        signal.alarm(0)
        if directory is not None:
            os.close(directory)


if __name__ == "__main__":
    emit(main())
