"""Offline checks for the sole guest → host inference boundary."""
import fcntl
import hashlib
import importlib.util
import os
from pathlib import Path
import subprocess
import tempfile
import unittest
from unittest.mock import patch

spec = importlib.util.spec_from_file_location("host", Path(__file__).parents[1] / "src/gpu-host.py")
host = importlib.util.module_from_spec(spec)
spec.loader.exec_module(host)


class HostSetup(unittest.TestCase):
    def setUp(self):
        home = tempfile.TemporaryDirectory()
        self.addCleanup(home.cleanup)
        self.home = Path(home.name)
        usage=self.enterContext(patch.object(host.shutil, "disk_usage"))
        usage.return_value.free=12 << 30
        self.root = self.home / ".local/share/creance/gpu"
        self.data = b"GGUF" + b"v" * (1 << 20)
        self.sha = hashlib.sha256(self.data).hexdigest()
        self.external = self.home / ".ollama/models/blobs" / ("sha256-" + self.sha)
        self.weight = self.root / self.external.name
        self.part = self.root / (self.external.name + ".part")
        self.enterContext(patch.dict(os.environ, HOME=home.name))
        self.enterContext(patch.multiple(host, WEIGHT=self.sha, WEIGHT_SIZE=len(self.data),
                                         SYSTEM_LIBS=()))
        self.proc = self.enterContext(patch.object(host.subprocess, "run", side_effect=self.commands))
        self.gpus = "GPU-1, 16384, 5100\nGPU-2, 12288, 7200\nGPU-3, 32768, N/A\n"
        self.downloads = []
        self.result = 0

    def commands(self, args, **kwargs):
        if args[0] == "/usr/bin/nvidia-smi":
            self.assertIn("--query-gpu=uuid,memory.total,memory.free", args)
            return subprocess.CompletedProcess(args, 0, self.gpus)
        self.downloads.append(args[0])
        if args[0] == "/bin/bash":
            self.assertIn("install_local_runtime", args[args.index("-c")+1])
            self.assertIn(str(self.root), args)
            self.runtime(self.root / "runtime/lib/ollama")
            return subprocess.CompletedProcess(args, 0)
        else:
            self.assertEqual(args[0:2], ["/usr/bin/curl","-q"])
            self.assertIn("https://registry.ollama.ai/v2/library/qwen2.5/blobs/sha256:" + self.sha, args)
            self.assertEqual(args[args.index("-C")+1], "-")
            self.assertEqual(args[args.index("--proto-redir")+1], "=https")
            self.assertEqual(args[args.index("--max-filesize")+1], str(len(self.data)))
            out = Path(args[args.index("-o")+1])
            self.assertEqual(out, self.part)
            with out.open("ab") as f:
                f.write(self.data[f.tell():(1 << 20) if self.result else None])
        return subprocess.CompletedProcess(args, self.result)

    def runtime(self, lib):
        backend = lib / "cuda_v13"
        backend.mkdir(parents=True)
        (backend / "libggml-cuda.so").touch()
        (lib / "llama-server").touch(mode=0o700)

    def test_review_reads_only_private_weight_and_never_mutates(self):
        self.external.parent.mkdir(parents=True)
        self.external.write_bytes(self.data)
        self.assertEqual(host.review_weight(), "missing")
        self.assertFalse(self.root.exists())
        self.root.mkdir(parents=True, mode=0o700)
        self.part.write_bytes(self.data[:1234])
        self.assertEqual(host.review_weight(), "partial")
        self.weight.write_bytes(self.data)
        self.assertEqual(host.review_weight(), "verified")
        self.weight.write_bytes(b"x" * len(self.data))
        self.assertTrue(host.setup("status")["weight"])
        self.assertEqual(host.review_weight(), "mismatch")
        self.assertEqual(self.part.read_bytes(), self.data[:1234])
        self.assertEqual(self.weight.read_bytes(), b"x" * len(self.data))
        self.assertEqual(self.external.read_bytes(), self.data)
        self.weight.write_bytes(b"short")
        self.assertEqual(host.review_weight(), "mismatch")
        self.assertEqual(self.downloads, [])

    def test_review_refuses_unsafe_busy_or_changed_files(self):
        self.root.mkdir(parents=True, mode=0o700)
        self.external.parent.mkdir(parents=True)
        self.external.write_bytes(self.data)
        self.weight.symlink_to(self.external)
        self.assertEqual(host.review_weight(), {"error":"storage"})
        self.weight.unlink()
        self.weight.write_bytes(self.data)
        fd = os.open(self.root, os.O_DIRECTORY)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX | fcntl.LOCK_NB)
            self.assertEqual(host.review_weight(), {"error":"busy"})
        finally:
            os.close(fd)
        digest = hashlib.file_digest
        def replace(stream, name):
            value = digest(stream, name)
            self.weight.unlink()
            self.weight.write_bytes(b"z" * len(self.data))
            return value
        with patch.object(host.hashlib, "file_digest", side_effect=replace):
            self.assertEqual(host.review_weight(), {"error":"storage"})
        self.assertFalse(self.proc.called)

    def test_explicit_download_route_for_runtime_and_weight(self):
        with patch.dict(os.environ, NO_PROXY="*", HTTPS_PROXY="http://invalid"):
            self.result = 18
            self.assertEqual(host.setup("install", "fixture", "7897"), {"error":"download"})
            self.assertFalse(self.weight.exists())
            self.assertTrue(self.part.exists())
            self.result = 0
            self.assertTrue(host.setup("install", "fixture", "7897")["weight"])
        commands = [call.args[0] for call in self.proc.call_args_list if call.args[0][0] != "/usr/bin/nvidia-smi"]
        self.assertEqual(self.downloads, ["/bin/bash", "/usr/bin/curl", "/usr/bin/curl"])
        self.assertEqual(commands[0][-2:], [str(self.root), "7897"])
        for cmd in commands[1:]:
            self.assertEqual(cmd[cmd.index("--proxy") + 1], "http://127.0.0.1:7897")
            self.assertEqual(cmd[cmd.index("--noproxy") + 1], "")
        self.assertEqual(self.weight.read_bytes(), self.data)

    def test_no_download_for_implicit_or_invalid_route(self):
        for route in [None, "", "0001", "0", "65536", "１２", "12\n", "--insecure",
                      "127.0.0.1:9000", "http://user:pass@elsewhere", "12; false"]:
            self.assertEqual(host.setup("install", "fixture", route), {"error":"route"})
        self.assertFalse(self.proc.called)
        self.assertFalse(self.root.exists())

    def test_direct_does_not_inherit_user_proxy(self):
        with patch.dict(os.environ, HTTPS_PROXY="http://invalid"):
            self.assertTrue(host.setup("install", "fixture", "direct")["weight"])
        runtime, model = [call.args[0] for call in self.proc.call_args_list if call.args[0][0] != "/usr/bin/nvidia-smi"]
        self.assertEqual(runtime[-1], "direct")
        self.assertNotIn("--proxy", model)
        self.assertEqual(model[model.index("--noproxy") + 1], "*")

    def test_python_preflight_before_download(self):
        with patch.object(host.sys, "version_info", (3, 10, 12)):
            for action in ("status", "install"):
                self.assertEqual(host.setup(action, "fixture"), {"error": "python"})
        self.assertFalse(self.proc.called)
        self.assertEqual(list(self.home.iterdir()), [])

    def test_status_and_install_select_single_card_no_write_without_gpu(self):
        self.assertEqual(host.setup("status"), dict(runtime=False, weight=False, total_mib=12288,
                                                    free_mib=7200, busy=False, cached_mib=0))
        self.gpus = "missing, N/A, N/A\nGPU-1, 2048, 99999"
        self.assertEqual(host.setup("status")["total_mib"], 0)
        self.assertEqual(host.setup("install", "fixture", "direct"), {"error": "gpu"})
        self.assertEqual(list(self.home.iterdir()), [])
        self.assertFalse(self.downloads)

    def test_group_writable_data_path_does_not_break_read_only_system_inference(self):
        self.home.chmod(0o750)
        local = self.home / ".local"
        local.mkdir()
        local.chmod(0o775)
        system = self.home / "test-system"
        self.runtime(system)
        self.external.parent.mkdir(parents=True)
        self.external.write_bytes(self.data)
        with patch.object(host, "SYSTEM_LIBS", (system,)), \
                patch.object(host, "receive", return_value={"targets":1}), \
                patch.object(host.subprocess, "Popen") as worker:
            worker.return_value.__enter__.return_value.poll.return_value = 1
            state = host.setup("status")
            self.assertTrue(state["weight"] and state["runtime"])
            host.run("/tmp")
            self.assertIn(self.external,worker.call_args.args[0])
            self.assertEqual(host.setup("install","fixture","direct"), {"error":"storage"})
            self.assertFalse((local / "share").exists())

    def test_no_private_path_escape_and_no_permissions_rewrite(self):
        outside = self.home / "elsewhere"
        outside.mkdir()
        local = self.home / ".local"
        local.symlink_to(outside)
        self.assertEqual(host.setup("install", "fixture", "direct"), {"error":"storage"})
        self.assertEqual(list(outside.iterdir()), [])
        local.unlink()
        local.mkdir()
        local.chmod(0o775)
        self.assertFalse(host.setup("status")["busy"])  # private HOME blocks traversal
        self.assertEqual(local.stat().st_mode & 0o777, 0o775)
        self.home.chmod(0o750)
        self.assertEqual(host.setup("install", "fixture", "direct"), {"error":"storage"})
        self.assertFalse(self.downloads)

    def test_cold_install_can_resume_without_modifying_external_models(self):
        self.external.parent.mkdir(parents=True)
        self.external.write_bytes(b"unrelated")
        self.result = 18
        self.runtime(self.home / ".local/lib/ollama/lib/ollama")
        self.assertEqual(host.setup("install", "fixture", "direct"), {"error": "download"})
        self.assertFalse(self.weight.exists())
        self.assertEqual(host.setup("status")["cached_mib"], 1)
        self.result = 0
        self.assertTrue(host.setup("install", "fixture", "direct")["weight"])
        self.assertEqual(self.weight.read_bytes(), self.data)
        self.assertFalse(self.part.exists())
        self.assertEqual(self.external.read_bytes(), b"unrelated")
        self.assertEqual(self.downloads, ["/usr/bin/curl", "/usr/bin/curl"])

    def test_checked_private_artifacts_reach_worker_and_reject_same_size_tampering(self):
        self.assertTrue(host.setup("install", "fixture", "direct")["runtime"])
        self.assertEqual(self.downloads, ["/bin/bash", "/usr/bin/curl"])
        self.assertEqual(host.setup("install", "fixture", "direct"), host.setup("status"))
        self.assertEqual(len(self.downloads), 2)
        with patch.object(host, "receive", return_value={"targets":1}), \
                patch.object(host.subprocess, "Popen") as worker:
            worker.return_value.__enter__.return_value.poll.return_value = 1
            host.run("/tmp")
            self.assertIn(self.weight, worker.call_args.args[0])
            self.assertEqual(worker.call_args.args[0][0], self.root / "runtime/lib/ollama/llama-server")
            self.assertEqual(worker.call_args.kwargs["env"]["CUDA_VISIBLE_DEVICES"], "GPU-2")
            self.weight.write_bytes(b"?" * len(self.data))
            self.assertEqual(host.run("/tmp"), {"error":"runtime"})
            self.assertEqual(worker.call_count, 1)

    def test_race_and_bad_partial_preserve_foreign_files(self):
        self.root.mkdir(mode=0o700, parents=True)
        fd = os.open(self.root, os.O_RDONLY)
        try:
            fcntl.flock(fd, fcntl.LOCK_EX)
            self.assertTrue(host.setup("status")["busy"])
            self.assertEqual(host.setup("install", "fixture", "direct"), {"error":"busy"})
        finally:
            os.close(fd)
        outside = self.home / "protected"
        outside.write_bytes(b"protected")
        self.part.symlink_to(outside)
        self.assertEqual(host.setup("install", "fixture", "direct"), {"error":"storage"})
        self.part.unlink()
        os.link(outside, self.part)
        self.assertEqual(host.setup("install", "fixture", "direct"), {"error":"storage"})
        self.assertFalse(self.downloads)
        self.assertEqual(outside.read_bytes(), b"protected")
        self.part.unlink()
        self.part.write_bytes(b"?")
        self.assertEqual(host.setup("install", "fixture", "direct"), {"error":"download"})
        self.assertFalse(self.part.exists())
        self.assertFalse(self.weight.exists())

    def test_external_weight_reuse_and_hash_check_only_on_use(self):
        self.external.parent.mkdir(parents=True)
        self.external.write_bytes(self.data)
        self.runtime(self.home / ".local/lib/ollama/lib/ollama")
        with patch.object(host.hashlib, "file_digest", side_effect=AssertionError):
            self.assertTrue(host.setup("status")["weight"])
        self.assertTrue(host.setup("install", "fixture", "direct")["weight"])
        self.assertFalse(self.downloads)
        self.assertFalse(self.weight.exists())
        self.assertEqual(self.external.read_bytes(), self.data)


class Boundary(unittest.TestCase):
    def test_text_only_and_fixed_budget(self):
        messages = [{"role":"user","content":"hi"}]
        tools = [{"type":"function","function":{"name":"read","parameters":{"type":"object"}}}]
        body = host.payload(dict(messages=messages, tools=tools))
        self.assertEqual(body["messages"], messages)
        self.assertEqual(body["tools"], tools)
        self.assertTrue(body["stream"])
        self.assertEqual(body["max_tokens"], 1536)
        for bad in [
            dict(messages=messages, tools=[], model="other"),
            dict(messages=messages, tools=[], url="/admin"),
            dict(messages=[dict(role="user", content=[{"type":"image_url"}])], tools=[]),
            dict(messages=messages, tools=[dict(type="function",function=dict(name="bash"))]),
            dict(messages=[dict(role="system", content="x", images=["file://a"])], tools=[]),
        ]:
            with self.assertRaises(ValueError):
                host.payload(bad)

    def test_no_repeated_edit_after_tool_result(self):
        tools = [{"type":"function","function":{"name":"write"}}]
        messages = [{"role":"assistant","tool_calls":[{"id":"x","function":{"name":"write","arguments":"{}"}}]},
                    {"role":"tool","tool_call_id":"x","content":"Wrote file successfully: solution.py"}]
        self.assertFalse(host.payload(dict(messages=messages, tools=tools)).get("tools"))

    def test_distinct_files_keep_tools_until_last_success(self):
        tools = [{"type":"function","function":{"name":"edit"}}]
        messages = [{"role":"tool","content": "Edited cart.py (1 change)"}]*2
        self.assertEqual(host.payload(dict(messages=messages,tools=tools),2)["tools"],tools)
        messages.append({"role":"tool","content":"Wrote file successfully: vat.py"})
        self.assertNotIn("tools", host.payload(dict(messages=messages,tools=tools),2))

    def test_alarm_is_not_recoverable_socket_error(self):
        try:
            host.expire()
        except OSError:
            self.fail("deadline swallowed during health poll")
        except Exception:
            return
        self.fail("deadline missing")

    def test_wire_never_forwards_backend_metadata(self):
        wire = b'data: {"id":"chat-1","model":"/private","choices":[],"timings":{"path":"secret"}}\n\ndata: [DONE]\n\n'
        answer = host.clean_sse(wire)
        self.assertNotIn("private", answer)
        self.assertNotIn("secret", answer)
        self.assertIn("[DONE]", answer)
        with self.assertRaises(ValueError):
            host.clean_sse(wire.split(b"data: [DONE]")[0])
        with self.assertRaises(ValueError):
            host.clean_sse(b'data: {"error":"oops"}\n\ndata: [DONE]\n\n')

    def test_attest_only_own_pid_and_require_resident_weights(self):
        self.assertEqual(host.vram(13, "123, 8000\n13, 5056\n"), 5056)
        for report in ["13, 0","123, 9000", "13, [N/A]", "13, 123"]:
            self.assertEqual(host.vram(13, report), 0)


if __name__ == "__main__":
    unittest.main()
