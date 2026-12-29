"""Loopback-only OpenCode stand-in in a fresh guest HOME."""
import hashlib
import json
import os
import runpy
from unittest.mock import patch
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPT = Path(__file__).resolve().parents[1] / "src/gpu-guest.py"
CLI = r'''#!/usr/bin/python3 -I
import json, os, pathlib, sys, urllib.request
home = pathlib.Path.home()
assert "CREANCE_TASK" not in os.environ and "SECRET" not in os.environ
assert home not in pathlib.Path(__file__).parents
if sys.argv[1] == "--version":
    print("opencode v2.6.7")
    sys.exit()
assert sys.argv[1] == "run" and "--standalone" in sys.argv and "--title" in sys.argv
assert sys.argv[sys.argv.index("--format")+1] == "json"
config = json.loads((home / ".config/opencode/opencode.json").read_bytes())
permissions = config["agents"][config["default_agent"]]["permissions"]
paths = sorted(p.name for p in pathlib.Path.cwd().glob("*.py")) or ["solution.py"]
assert permissions[0] == {"action":"*", "resource":"*", "effect":"deny"}
assert sorted(permissions[1:], key=lambda p:(p["resource"],p["action"])) == [
    {"action":action,"resource":path,"effect":"allow"}
    for path in paths for action in ("edit","read")]
assert not pathlib.Path("private.txt").exists()
provider = config["providers"]["local"]
url = provider["settings"]["baseURL"] + "/chat/completions"
assert url.startswith("http://127.0.0.1:")
file = pathlib.Path(paths[0])
content = file.read_text() if file.exists() else ""
body = json.dumps({"messages":[{"role":"user","content":content}],
                   "tools":[{"type":"function","function":{"name":t}} for t in ["read","write","edit","shell"]]}).encode()
assert "Implement cart" not in str(sys.argv) and "Implement cart" in sys.stdin.read()
try:
    urllib.request.urlopen(urllib.request.Request(url,data=body),timeout=3)
    sys.exit(2)
except urllib.error.HTTPError as exc:
    assert exc.code == 403
assert len(provider["headers"]["X-Creance-Task"]) >= 32
request = urllib.request.Request(url, data=body, headers=provider["headers"])
with urllib.request.urlopen(request, timeout=4) as response:
    assert response.headers.get_content_type() == "text/event-stream"
    assert response.read() == b"data: [DONE]\n\n"
for name in paths:
    file = pathlib.Path(name)
    content = file.read_text() if file.exists() else ""
    if content != "unchanged":
        file.write_text("return 1" if content=="bad_scope" else "x = (" if content == "invalid" else "answer = 42\n")
    if content == "extra": pathlib.Path("secret.py").write_text("x = 1")
    print(json.dumps({"type":"tool_use","part":{"tool":"write","state":{
        "input":{"path":name if content != "wrong" else "else.py"}, "status": "error" if content == "failed" else "completed"}}}))
'''

class Guest(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.home = Path(temp.name)
        self.folder = self.home / "Creance"
        self.folder.mkdir()
        self.cli = self.home / ".opencode/bin/opencode"
        self.cli.parent.mkdir(parents=True)
        self.cli.write_text(CLI)
        self.cli.chmod(0o700)

    def task(self, files=("cart.py",), start=True):
        env = dict(HOME=str(self.home), PATH="/usr/bin:/bin", SECRET="hidden",
                   CREANCE_TASK=json.dumps({"files":files, "task":"Implement cart"}))
        wire = json.dumps({"start":start}) + "\n" + json.dumps({"sse":"data: [DONE]\n\n"}) + "\n"
        p = subprocess.run([sys.executable, "-IB", SCRIPT], env=env, cwd=self.home,
                           input=wire, text=True, capture_output=True, timeout=8)
        self.assertEqual(p.returncode, 0, p.stderr)
        self.assertFalse(p.stderr)
        return [json.loads(line) for line in p.stdout.splitlines()]

    def adopt(self, folder, item):
        env = dict(HOME=str(self.home),PATH="/usr/bin:/bin",CREANCE_TASK=json.dumps(
            {"folder":folder,"name":item["name"],"sha256":item["sha256"]}))
        proc = subprocess.run([sys.executable,"-IB",SCRIPT,"adopt"],env=env,cwd=self.home,
                              capture_output=True,text=True,timeout=4,check=True)
        return json.loads(proc.stdout)

    def test_adoption_sync_error_removes_only_our_stage(self):
        guest = runpy.run_path(str(SCRIPT))
        ident = "a" * 24
        proposal = self.folder / ("proposal-" + ident)
        proposal.mkdir()
        name = "cart.py"
        (proposal / name).write_text("subtotal = 0")
        task = {"folder": "~/Creance/" + proposal.name, "name": name,
                "sha256": guest["digest"]("subtotal = 0")}
        fd = os.open(self.folder, os.O_DIRECTORY | os.O_RDONLY)
        self.addCleanup(os.close, fd)
        with patch("os.fsync", side_effect=OSError("disk full")):
            with self.assertRaises(OSError):
                guest["adopt"](fd, task)
        self.assertEqual(list(self.folder.iterdir()), [proposal])
        collision = self.folder / (".copy-" + ident)
        collision.write_text("existing")
        with patch("secrets.token_hex", return_value=ident):
            with self.assertRaises(FileExistsError):
                guest["adopt"](fd, task)
        self.assertEqual(collision.read_text(), "existing")
        self.assertEqual((proposal / name).read_text(), "subtotal = 0")

    def test_copies_diff_and_selected_adoption(self):
        for path in ["cart.py", "vat.py"]:
            (self.folder / path).write_text("answer = 0\n")
        (self.folder / "private.txt").write_text("do not include")
        for names in (["cart.py","vat.py"], ["cart.py"], []):
            ready, call, result = self.task(names)
            self.assertEqual(ready, {"targets":len(names) or 1})
            self.assertEqual(set(call), {"messages", "tools"})
            self.assertEqual(call["messages"][0]["content"], "answer = 0\n" if names else "")
            self.assertEqual([t["function"]["name"] for t in call["tools"]], ["read", "write", "edit"])
            expected = names or ["solution.py"]
            self.assertEqual(result["edits"],len(expected))
            self.assertRegex(result["folder"],r"^~/Creance/proposal-[0-9a-f]{24}$")
            folder = self.home / result["folder"][2:]
            self.assertEqual([i["name"] for i in result["changes"]],expected)
            for item in result["changes"]:
                self.assertIn("+answer = 42",item["diff"])
                self.assertEqual(item["sha256"],hashlib.sha256(b"answer = 42\n").hexdigest())
                self.assertEqual((folder / item["name"]).read_text(),"answer = 42\n")
            first = result["changes"][0]
            accepted = self.adopt(result["folder"], first)["file"]
            self.assertEqual(accepted, result["folder"].replace("proposal-", "accepted-")+"-"+first["name"])
            self.assertEqual((self.home / accepted[2:]).read_text(),"answer = 42\n")
            self.assertIn("error", self.adopt(result["folder"], first))
            if len(expected)>1:
                other = result["changes"][1]
                (folder / other["name"]).write_text("tampered = True")
                self.assertIn("error",self.adopt(result["folder"],other))
                self.assertIn("error",self.adopt("../bad",other))
                self.assertIn("error",self.adopt(result["folder"],dict(other,name="../bad.py")))
                self.assertFalse(list(self.folder.glob("accepted-*-vat.py")))
        for path in ["cart.py","vat.py"]:
            self.assertEqual((self.folder / path).read_text(),"answer = 0\n")

    def test_no_partial_publish_or_extra_files(self):
        (self.folder / "a.py").write_text("ok")
        for error in ["invalid","failed","wrong","extra"]:
            (self.folder / "b.py").write_text(error)
            self.assertEqual(self.task(["a.py","b.py"])[-1], {"error":"edit"})
        self.assertFalse(list(self.folder.glob("proposal-*")))
        for name in ["a.py","b.py","c.py"]:
            (self.folder / name).write_text("x"*6000)
        for bad in [["a.py","b.py","c.py"],["a.py","a.py"],[""],"a.py"]:
            self.assertEqual(self.task(bad),[{"error":"source"}])

    def test_preflight_rejects_unsafe_source_and_missing_cli(self):
        target = self.home / "other.py"
        target.write_text("private")
        (self.folder / "sym.py").symlink_to(target)
        os.link(target, self.folder / "link.py")
        os.mkfifo(self.folder / "fifo.py")
        (self.folder / "large.py").write_bytes(b"x" * 8193)
        for name in ["../other.py", "sym.py", "link.py", "fifo.py", "large.py", "missing.py"]:
            self.assertEqual(self.task([name]), [{"error":"source"}])
        self.cli.write_text(CLI.replace("v2.6.7", "v2.6.70"))
        self.assertEqual(self.task([]), [{"error":"cli"}])
        self.cli.unlink()
        self.assertEqual(self.task([]), [{"error":"cli"}])

    def test_no_false_success(self):
        for source in ("failed", "invalid", "bad_scope", "unchanged"):
            (self.folder / "cart.py").write_text(source)
            self.assertEqual(self.task()[-1], {"error":"edit"})
        self.assertEqual(self.task(start=False), [{"targets":1}, {"error":"edit"}])
        self.assertFalse(list(self.folder.glob("proposal-*")))

if __name__ == "__main__":
    unittest.main()
