"""Guest helper contracts. No host services, network, or real HOME."""
import hashlib
import json
import runpy
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch

SRC = Path(__file__).resolve().parents[1] / "src" / "local-models.py"
TEMPLATE = json.loads((SRC.parents[3] / "docs/examples/opencode-local.json").read_bytes())
MODEL = "qwen2.5:7b-instruct"
DIGEST = "a" * 64


class ColdInstall(unittest.TestCase):
    def test_04026_embedded_manifest_requires_exact_verified_source(self):
        installed = runpy.run_path(str(SRC))["installed"]
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            library = root / "library"
            path = library / "manifests/registry.ollama.ai/library/qwen2.5/7b-instruct"
            path.parent.mkdir(parents=True)
            blobs = library / "blobs"
            blobs.mkdir()
            blob = b"fixture"
            layer = {"digest": "sha256:" + hashlib.sha256(blob).hexdigest(), "size": len(blob)}
            (blobs / layer["digest"].replace(":", "-")).write_bytes(blob)
            model = {"config": layer, "layers": [layer]}
            source = json.dumps(model, separators=(",", ":")).encode()
            pin = hashlib.sha256(source).hexdigest()
            embedded = blobs / ("sha256-" + pin)
            anchor = {"mediaType": "application/vnd.docker.distribution.manifest.v2+json",
                      "digest": "sha256:" + pin, "size": len(source)}
            model["layers"].append(anchor)
            local = json.dumps(model, separators=(",", ":")).encode()
            path.write_bytes(local)
            self.assertFalse(installed(root, MODEL, pin))
            embedded.write_bytes(source)
            self.assertTrue(installed(root, MODEL, pin))
            embedded.write_bytes(b"!" + source[1:])
            self.assertFalse(installed(root, MODEL, pin))
            embedded.write_bytes(source)
            for bad in [local.replace(b"application/vnd.docker", b"application/vnd.fake"),
                        local.replace(b'"size":7', b'"size":8'), b" " + local]:
                path.write_bytes(bad)
                self.assertFalse(installed(root, MODEL, pin))
            path.write_bytes(source)
            self.assertTrue(installed(root, MODEL, pin))

    def test_interrupted_pull_restart_install_select_launch(self):
        with tempfile.TemporaryDirectory() as tmp:
            root = Path(tmp)
            binary = root / "runtime/bin/ollama"
            binary.parent.mkdir(parents=True)
            binary.touch(mode=0o700)
            self.exercise_restart(root)

    def exercise_restart(self, root):
        # Also exercised on the package unpacked by local_model_runtime.rs.
        binary = root / "runtime/bin/ollama"
        library = root / "library"
        manifest = library / "manifests/registry.ollama.ai/library/qwen2.5/7b-instruct"
        data = b"fixture model"
        layer = {"digest": "sha256:" + hashlib.sha256(data).hexdigest(), "size": len(data)}
        raw = json.dumps({"config": layer, "layers": [layer]}).encode()
        digest = hashlib.sha256(raw).hexdigest()
        blob = library / "blobs" / layer["digest"].replace(":", "-")
        partial = blob.with_name(blob.name + "-partial")
        manage = runpy.run_path(str(SRC))["manage"]
        loaded = []

        def invoke(action, name=MODEL):
            return manage(root, action, name, {MODEL: [digest, 21433]}, TEMPLATE)

        def request(path, payload=None, **kw):
            if path == "/api/pull":
                if not partial.exists():
                    blob.parent.mkdir(parents=True)
                    partial.write_bytes(data[:3])
                    raise TimeoutError()
                self.assertEqual(partial.read_bytes(), data[:3])
                blob.write_bytes(data)
                partial.unlink()
                manifest.parent.mkdir(parents=True)
                manifest.write_bytes(raw)
                return {"status": "success"}
            if path == "/api/generate":
                loaded.append({"name": MODEL, "digest": digest, "size_vram": 0})
                return {"done": True, "done_reason": "load"}
            if path == "/api/ps":
                return {"models": loaded}
            raise AssertionError(path)

        pid = root / "server.pid"
        manage.__globals__.update(request=request, owned=lambda *_: pid.exists())
        with patch("socket.socket"), patch("subprocess.Popen") as spawn:
            spawn.return_value.pid = 123
            spawn.return_value.poll.return_value = None
            self.assertTrue(invoke("status", "")["runtime"])
            spawn.assert_not_called()
            with self.assertRaises(TimeoutError):
                invoke("install")
            self.assertNotIn("OLLAMA_NOPRUNE", spawn.call_args.kwargs["env"])
            pid.unlink()
            self.assertFalse(invoke("status", "")["installed"])
            state = invoke("install")
            self.assertEqual(spawn.call_args.args[0], [binary, "serve"])
            env = spawn.call_args.kwargs["env"]
            self.assertEqual(env["OLLAMA_MODELS"], str(library))
            self.assertEqual(env.get("OLLAMA_NOPRUNE"), "1")
            self.assertEqual(state["installed"], [MODEL])
            self.assertFalse(state["selected"])
            self.assertFalse(state["loaded"])
            self.assertEqual(invoke("select")["selected"], MODEL)
            pid.unlink()
            self.assertEqual(invoke("launch", ""), MODEL)
            self.assertNotIn("OLLAMA_NOPRUNE", spawn.call_args.kwargs["env"])
            self.assertEqual(spawn.call_count, 3)


class LocalModels(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.selection = self.root / "selected"
        self.selection.write_text("old")
        self.app = runpy.run_path(str(SRC))["manage"]
        self.globals = self.app.__globals__
        self.ps = {"models": [{"name": MODEL, "digest": DIGEST, "size_vram": 1024}]}
        self.warm = {"done": True, "done_reason": "load"}
        def request(path, payload=None, **kw):
            if path == "/api/ps":
                return self.ps
            if path == "/api/generate":
                self.assertEqual(payload["model"], MODEL)
                self.assertNotIn("prompt", payload)
                return self.warm
            raise AssertionError(path)
        self.globals.update(request=request, server=lambda *args: True,
                            installed=lambda *args: True, runtime=lambda *args: Path("/unused"))

    def action(self, op="select", model=MODEL):
        return self.app(self.root, op, model, {MODEL: [DIGEST, 21433], "old": ["b" * 64, 21431]}, TEMPLATE)

    def test_background_service_uses_distinct_ports_and_preserves_registration(self):
        self.globals.update(installed=lambda *a: True)
        profiles = self.root / "profiles"
        for name, port in [("old", 21431), (MODEL, 21433)]:
            self.selection.write_text(name)
            state = profiles / name / ".local/state/opencode/service.json"
            state.parent.mkdir(parents=True)
            state.write_text("existing registration")
            self.assertEqual(self.action("launch",""), name)
            config = profiles / name / ".config/opencode/service.json"
            settings = {"port": port, "hostname": "127.0.0.1"}
            self.assertEqual(json.loads(config.read_bytes()), settings)
            settings["password"] = "generated-by-opencode"
            config.write_text(json.dumps(settings))
            self.assertEqual(self.action("launch",""), name)
            self.assertEqual(json.loads(config.read_bytes()), settings)
            config.write_text(json.dumps(dict(settings, hostname="example.test")))
            with self.assertRaisesRegex(RuntimeError, "profile"):
                self.action("launch","")
            self.assertEqual(state.read_text(), "existing registration")
        config.write_text('{"port":49374}')
        with self.assertRaisesRegex(RuntimeError, "profile"):
            self.action("launch","")
        self.assertEqual(config.read_text(), '{"port":49374}')

    def test_unverified_load_cannot_replace_selection(self):
        for response in [{}, {"done": True}, {"done": False, "done_reason": "load"}]:
            self.warm = response
            with self.assertRaises(RuntimeError):
                self.action()
            self.assertEqual(self.selection.read_text(), "old")
        self.warm = {"done": True, "done_reason": "load"}
        self.ps["models"][0]["digest"] = "0" * 64
        with self.assertRaises(RuntimeError):
            self.action()
        self.assertEqual(self.selection.read_text(), "old")

    def test_switch_restart_restore_preserve_profile_and_config(self):
        sentinel = self.root / ".config/opencode/opencode.json"
        sentinel.parent.mkdir(parents=True)
        sentinel.write_text("original")
        self.assertEqual(self.action()["selected"], MODEL)
        self.assertEqual(self.selection.read_text(), MODEL)
        profile = self.root / "profiles" / MODEL / ".config/opencode/opencode.json"
        settings = json.loads(profile.read_bytes())["providers"]["local"]
        self.assertEqual(settings["models"]["coder"]["modelID"], MODEL)
        self.assertEqual(settings["models"]["coder"]["capabilities"]["reasoning"], {"supported": False})
        self.assertEqual(settings["settings"]["baseURL"], "http://127.0.0.1:11439/v1")
        self.assertEqual(self.action("launch",""), MODEL)
        self.assertEqual(self.action("select","")["selected"], "")
        self.assertTrue(profile.exists())
        self.assertEqual(sentinel.read_text(), "original")

    def test_refuse_unowned_profile_edits(self):
        self.action()
        profile = self.root / "profiles" / MODEL / ".config/opencode/opencode.json"
        profile.write_text("manual")
        self.selection.write_text("old")
        with self.assertRaises(RuntimeError):
            self.action()
        self.assertEqual(profile.read_text(), "manual")
        self.assertEqual(self.selection.read_text(), "old")

    def test_failed_publish_leaves_selection_untouched(self):
        with patch("os.replace", side_effect=OSError("no space")), self.assertRaises(OSError):
            self.action()
        self.assertEqual(self.selection.read_text(), "old")

    def test_unknown_or_missing_model_never_starts_a_pull(self):
        self.globals.update(installed=lambda *args: False)
        for model in [MODEL,"../../other"]:
            with self.assertRaises(RuntimeError):
                self.action("select", model)
        self.assertEqual(self.selection.read_text(), "old")

    def test_telemetry_failure_does_not_block_recovery_or_confirm_switch(self):
        with patch.dict(self.globals, request=lambda *a, **k: self._timeout()):
            self.assertEqual(self.action("status", "")["loaded"][MODEL], None)
            with self.assertRaises(TimeoutError):
                self.action()
            self.assertEqual(self.selection.read_text(), "old")
            self.selection.write_bytes(b"\xff")
            self.assertEqual(self.action("select", "")["selected"], "")
            self.assertFalse(self.selection.exists())

    @staticmethod
    def _timeout():
        raise TimeoutError()

    def test_pull_requires_verified_manifest_and_does_not_select(self):
        def download(path, payload, timeout):
            self.assertEqual(path, "/api/pull")
            self.assertEqual(payload, {"model": MODEL, "stream": False})
            self.assertGreaterEqual(timeout, 4700000000 / 250000)
            return {"status": "success"}
        self.globals.update(installed=lambda *a: False, request=download)
        with self.assertRaisesRegex(RuntimeError, "download"):
            self.action("install")
        self.assertEqual(self.selection.read_text(), "old")

    def test_partial_runtime_reports_only_regular_cached_bytes(self):
        self.globals.update(runtime=lambda *a: None)
        part = self.root / ".ollama-0.40.26-amd64.tar.zst.part"
        with part.open("wb") as f:
            f.truncate(4194305)
        self.assertEqual(self.action("status", "")["runtime_cached_mib"], 4)
        part.rename(self.root / "other")
        part.symlink_to(self.root / "other")
        self.assertEqual(self.action("status", "")["runtime_cached_mib"], 0)


if __name__ == "__main__":
    unittest.main()
