"""Exercise the guest installer offline. Uses no system package manager state."""
import base64
import copy
import datetime
import hashlib
import os
from pathlib import Path
import runpy
import time
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "src/desktop"))
import installer as desktop


class Installation(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="desktop install ")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.app = "claude-desktop"
        self.dest = self.root / self.app
        self.name = "usr/lib/claude-desktop/claude-desktop"

    def test_github_release_signature_binds_the_exact_identity_and_asset(self):
        proof = desktop.TRUST["opencode-desktop"]
        for arch, prefix in [("amd64", "f328f3c9c665"), ("arm64", "cc5722fa87ee")]:
            pkg = desktop.github_package(proof, arch, self.root)
            self.assertTrue(pkg.digest.startswith(prefix))
            self.assertTrue(pkg.url.endswith(f"/v2.6.7/opencode-desktop-linux-{arch}.deb"))
        bad = copy.deepcopy(proof)
        bad["signature"] = base64.b64encode(b"bad").decode()
        with self.assertRaises(desktop.Refused):
            desktop.github_package(bad, "amd64", self.root)
        bad = copy.deepcopy(proof)
        bad["payload"] = base64.b64encode(base64.b64decode(bad["payload"]) + b" ").decode()
        with self.assertRaises(desktop.Refused):
            desktop.github_package(bad, "amd64", self.root)
        with self.assertRaises(desktop.Refused):
            desktop.github_package(proof, "riscv64", self.root)

    def test_real_vendor_signatures_are_checked_before_index_parsing(self):
        fixtures = Path(__file__).with_name("desktop-signatures")
        for name in ["claude-desktop", "chatgpt"]:
            signed = (fixtures / (name + ".Release")).read_bytes()
            sig = (fixtures / (name + ".sig")).read_bytes()
            trust = desktop.TRUST[name]
            desktop.check_release(trust, self.root, signed, sig)
            for release, signature in [(signed+b"abc",sig),(signed,b""),(signed,sig[:-70])]:
                with self.assertRaises(desktop.Refused):
                    desktop.check_release(trust, self.root, release, signature)
            other = "chatgpt" if name == "claude-desktop" else "claude-desktop"
            with self.assertRaises(desktop.Refused):
                desktop.check_release(desktop.TRUST[other], self.root, signed, sig)

    def test_apt_binds_date_digest_size_name_version_arch_and_location(self):
        valid = ("Package: chatgpt\nVersion: 26.1218.42203\nArchitecture: amd64\n"
                 "Filename: pool/main/c/chatgpt/chatgpt_26.1218.42203_amd64.deb\n"
                 "Size: 43\nSHA256: " + "1"*64 + "\n")
        def parse(index, change=lambda x:x):
            data = index.encode()
            release = ("Date: Tue, 22 Dec 2026 06:53:15 +0000\nSuite: stable\nSHA256:\n "
                       + hashlib.sha256(data).hexdigest() + f" {len(data)} main/binary-amd64/Packages\n")
            now = datetime.datetime(2026, 12, 23, tzinfo=datetime.timezone.utc)
            return desktop.apt_package("chatgpt","amd64",change(release),data,now)
        self.assertEqual(parse(valid).size,43)
        for old, new in [("Package: chatgpt","Package: other"), ("amd64","arm64"),
                         ("26.1218.42203","1.2.3"), ("pool/", "../"), ("pool/", "https://other/"),
                         ("Size: 43","Size: 2\nSize: 43"), ("Size: 43","Size: 0"),
                         ("Size: 43","Size: 4294967296"),("1"*64,"deadbeef")]:
            with self.assertRaises(desktop.Refused, msg=old):
                parse(valid.replace(old,new))
        for f in [lambda x:x.replace("2026","2024"), lambda x:x.replace("2026","2030"),
                  lambda x:x.replace("SHA256:\n ", "SHA256:\n 0"),
                  lambda x:x.replace(" main/", "1 main/"),
                  lambda x:x+"Valid-Until: Tue, 22 Dec 2026 06:54:00 +0000\n"]:
            with self.assertRaises(desktop.Refused):
                parse(valid, f)

    def package(self, version="19.56994.1"):
        tree = self.root / ("fixture-" + version)
        exe = tree / self.name
        exe.parent.mkdir(parents=True)
        shutil.copyfile("/bin/true",exe)
        exe.chmod(0o755)
        (tree/"DEBIAN").mkdir()
        (tree/"DEBIAN").chmod(0o755)  # dpkg-deb enforces this even with a private umask.
        (tree/"DEBIAN/control").write_text(
            f"Package: {self.app}\nVersion: {version}\nArchitecture: {desktop.architecture()}\n"
            "Maintainer: Test <test@example.invalid>\nDescription: Test\n")
        postinst = tree/"DEBIAN/postinst"
        postinst.write_text(f"#!/bin/sh\ntouch '{self.root}/must-not-run'\n")
        postinst.chmod(0o755)
        data = self.root/"fixture.deb"
        subprocess.run(["dpkg-deb","--build",tree,data],check=True,stdout=subprocess.DEVNULL)
        content = data.read_bytes()
        pkg = desktop.Package("https://example.invalid/fixture",hashlib.sha256(content).hexdigest(),
                              len(content),version)
        return pkg, content

    def test_download_unpack_and_publication_failures_leave_no_live_tree(self):
        pkg, data = self.package()
        original = self.root/"untouched"
        original.write_text("keep")
        def corrupt(pkg, path, *args):
            path.write_bytes(bytes(len(data)))
        def good(pkg, path, *args):
            path.write_bytes(data)
        with patch.object(desktop,"resolve",return_value=pkg):
            with patch.object(desktop,"assemble_package",side_effect=corrupt), patch.object(desktop,"unpack") as unpack:
                with self.assertRaises(desktop.Refused):
                    desktop.install(self.app,self.root)
                unpack.assert_not_called()
            with patch.object(desktop,"assemble_package",side_effect=good):
                for target in ("unpack", "publish"):
                    with patch.object(desktop,target,side_effect=OSError("full")):
                        with self.assertRaises(OSError):
                            desktop.install(self.app,self.root)
                    self.assertFalse(self.dest.exists())
                    self.assertFalse(list(self.root.glob(".stage-*")))
                interrupted = self.root/".stage-interrupted"
                interrupted.mkdir()
                (interrupted/"partial.deb").touch()
                desktop.install(self.app,self.root)
                self.assertFalse(interrupted.exists())
                self.assertTrue(os.access(self.dest/self.name,os.X_OK))
                self.assertFalse((self.root/"must-not-run").exists())
                self.assertEqual(original.read_text(),"keep")
        with patch.object(desktop,"resolve",side_effect=AssertionError("duplicate download")):
            desktop.install(self.app,self.root)
            (self.dest/self.name).unlink()
            with self.assertRaises(desktop.Refused):
                desktop.install(self.app,self.root)

    def fresh_install(self):
        pkg, content = self.package()
        with patch.object(desktop, "resolve", return_value=pkg), self.responses(content)[1]:
            desktop.install(self.app, self.root)
        return pkg

    def test_update_exchanges_only_a_managed_version_under_the_same_lock(self):
        first = self.fresh_install()
        receipt = self.dest / ".creance-version"
        self.assertEqual(receipt.read_bytes(), b"19.56994.1\n")
        old = self.dest.stat().st_ino
        new, content = self.package("19.56994.10")
        def update():
            return desktop.install(self.app, self.root, update=True)
        with patch.object(desktop, "resolve", return_value=new):
            with patch.object(desktop, "assemble_package") as assemble:
                def corrupt(pkg, path, *args):
                    path.write_bytes(b"bad data")
                assemble.side_effect = corrupt
                with self.assertRaisesRegex(desktop.Refused, "摘要"):
                    update()
                self.assertEqual(self.dest.stat().st_ino, old)
            calls, download = self.responses(content)
            with download:
                with patch.object(desktop, "exchange", side_effect=OSError("unsupported")), self.assertRaises(OSError):
                    update()
                self.assertEqual(self.dest.stat().st_ino, old)
                self.assertEqual(receipt.read_text(), first.version + "\n")
                self.assertEqual(update(), (first.version, new.version))
                self.assertEqual(calls, [(0, len(content) - 1)])
            self.assertNotEqual(self.dest.stat().st_ino, old)
            self.assertTrue((self.dest / "launch").is_file())
            self.assertEqual(receipt.read_text(), new.version + "\n")
            self.assertFalse(list(self.root.glob(".stage-*")))
        with patch.object(desktop, "assemble_package", side_effect=AssertionError("no downloads")):
            with patch.object(desktop, "resolve", return_value=new):
                self.assertEqual(update(), (new.version, new.version))
            with patch.object(desktop, "resolve", return_value=first), self.assertRaisesRegex(desktop.Refused, "降级"):
                update()
            with patch.object(desktop, "resolve", side_effect=desktop.Refused("签名")), self.assertRaisesRegex(desktop.Refused, "签名"):
                update()
            self.assertEqual(receipt.read_text(), new.version + "\n")
        self.assertFalse((self.root/"must-not-run").exists())

    def test_post_exchange_sync_failure_is_unconfirmed_and_retry_detects_commit(self):
        initial = self.fresh_install()
        new, content = self.package("20.1.1")
        sync = desktop.sync_directory

        def fail_parent(path):
            if path == self.root:
                raise OSError("directory not synced")
            sync(path)

        with patch.object(desktop, "resolve", return_value=new):
            with self.responses(content)[1], patch.object(desktop, "sync_directory", side_effect=fail_parent):
                with self.assertRaisesRegex(desktop.Refused, "落盘未确认"):
                    desktop.install(self.app, self.root, update=True)
            self.assertNotEqual(initial.version, new.version)
            self.assertEqual(desktop.read_version(self.dest), new.version)
            with patch.object(desktop, "assemble_package", side_effect=AssertionError("duplicate download")):
                pair = desktop.install(self.app, self.root, update=True)
            self.assertEqual(pair, (new.version, new.version))

    def test_update_rejects_unknown_or_unsupported_installs_before_download(self):
        with patch.object(desktop, "resolve", side_effect=AssertionError("no downloads")):
            for app in (self.app, "opencode-desktop", "bad"):
                with self.assertRaises(desktop.Refused):
                    desktop.install(app, self.root, update=True)
        self.fresh_install()
        receipt = self.dest / ".creance-version"
        old = self.dest.stat().st_ino
        with patch.object(desktop, "resolve", side_effect=AssertionError("no downloads")):
            receipt.unlink()
            for data in (None, "", "1.2\n", "1.2.3\n4.5.6\n", "1.2.3\x00\n", "../foo\n"):
                if data is not None:
                    receipt.write_text(data)
                    receipt.chmod(0o644)
                with self.assertRaises(desktop.Refused):
                    desktop.install(self.app, self.root, update=True)
            receipt.unlink()
            alt = self.root / "other"
            alt.write_text("19.56994.1\n")
            receipt.symlink_to(alt)
            with self.assertRaises(desktop.Refused):
                desktop.install(self.app, self.root, update=True)
            self.assertEqual(self.dest.stat().st_ino, old)
            self.assertEqual(alt.read_text(), "19.56994.1\n")

    def test_desktop_update_request_and_reply_are_bound_to_the_name_and_versions(self):
        import contextlib
        import io
        with patch("socket.socket") as channel, patch.object(sys, "argv", ["update-v1", self.app]):
            conn = channel.return_value.__enter__.return_value
            receive = conn.makefile.return_value.readline
            request = self.root / "update-v1"
            request.symlink_to(Path(desktop.__file__).with_name("request"))
            for reply in (b"ready claude-desktop\n", b"updated chatgpt 1.2.3 1.2.4\n",
                          b"updated claude-desktop 1.2.3 1.2.x\n", b""):
                receive.return_value = reply
                with self.assertRaises(SystemExit):
                    runpy.run_path(str(request))
            receive.return_value = b"updated claude-desktop 1.2.3 1.2.4\n"
            buf = io.StringIO()
            with contextlib.redirect_stdout(buf):
                runpy.run_path(str(request))
            conn.sendall.assert_called_with(b"update claude-desktop\n")
            self.assertEqual(buf.getvalue(), "1.2.3 1.2.4\n")

    def responses(self, data, reply=None):
        calls = []
        run = subprocess.run

        def transfer(args, **kwargs):
            if args[0] != "curl":
                return run(args, **kwargs)
            self.assertEqual(args[1], "-q")
            self.assertIn("--noproxy", args)
            self.assertNotIn("--retry-all-errors", args)
            self.assertIn("--write-out", args)
            start, end = map(int, args[args.index("--range") + 1].split("-"))
            self.assertLessEqual(end, len(data) - 1)
            self.assertEqual(int(args[args.index("--max-filesize") + 1]), end - start + 1)
            calls.append((start, end))
            header = f"206\nbytes {start}-{end}/{len(data)}\n\n"
            body = data[start:end+1]
            code = 0
            if reply:
                code, header, body = reply(start, header, body)
            Path(args[args.index("--output") + 1]).write_bytes(body)
            return subprocess.CompletedProcess(args, code, header.encode(), b"")

        return calls, patch.object(subprocess, "run", side_effect=transfer)

    def test_verified_ranges_are_assembled_in_order_and_reused_after_restart(self):
        content = b"0123456789"
        pkg = desktop.Package("https://example.invalid/deb", hashlib.sha256(content).hexdigest(),
                              len(content), "1.0.0")
        path = self.root / "desktop.deb"
        def interrupt(start, header, body):
            if start == 3:
                return 28, header, body[:1]
            if start == 4:
                return 7, "000\n\n\n", b""
            return 0, header, body

        calls, mock = self.responses(content, interrupt)
        with mock, patch.object(desktop, "ATTEMPTS", 1), self.assertRaisesRegex(desktop.Refused, "续传"):
            desktop.assemble_package(pkg, path, self.root, time.monotonic()+60, chunk=3)
        self.assertIn((4, 5), calls)
        self.assertFalse(path.exists())
        calls, mock = self.responses(content)
        with mock:
            desktop.assemble_package(pkg, path, self.root, time.monotonic()+60, chunk=3)
        self.assertIn((4, 5), calls)
        self.assertNotIn((3, 5), calls)
        self.assertEqual(path.read_bytes(), content)

    def test_range_confusion_and_short_success_are_not_checkpoints(self):
        pkg, data = self.package()
        for mutate in [lambda h: h.replace("206", "200", 1), lambda h: h.replace("bytes 0-", "bytes 1-"),
                       lambda h: h.replace("/"+str(len(data)), "/999"), lambda h: "416\n\n\n",
                       lambda h: h.rstrip()+"\ngzip\n", lambda h: h.replace("bytes", "bogus")]:
            def wrong(start, header, body):
                return 0, mutate(header), body
            calls, mock = self.responses(data, wrong)
            with patch.object(desktop, "resolve", return_value=pkg), mock, self.assertRaises(desktop.Refused):
                desktop.install(self.app, self.root)
            self.assertEqual(calls, [(0, len(data)-1)])
            self.assertFalse(self.dest.exists())
        _, mock = self.responses(data, lambda start, header, body: (0, header, body[:-1]))
        with patch.object(desktop, "resolve", return_value=pkg), mock, self.assertRaises(desktop.Refused):
            desktop.install(self.app, self.root)

    def test_slow_network_retry_uses_only_the_remainder_and_never_skips_reverification(self):
        pkg, data = self.package()
        def slow(start, header, body):
            if start == 0:
                return 28, header, body[:81]
            if start == 81:
                return 18, header, body[:17]
            return 56, header, b""
        calls, mock = self.responses(data, slow)
        with patch.object(desktop, "resolve", return_value=pkg) as resolve, mock, \
                patch.object(desktop, "ATTEMPTS", 1), self.assertRaisesRegex(desktop.Refused, "续传"):
            desktop.install(self.app, self.root)
        self.assertEqual(calls, [(s, len(data)-1) for s in (0, 81, 98)])
        self.assertFalse(self.dest.exists())
        self.assertFalse(list(self.root.glob(".stage-*")))
        cache, = self.root.glob(".resume-*")
        self.assertEqual(cache.stat().st_mode & 0o777, 0o700)
        with patch.object(desktop, "resolve", side_effect=desktop.Refused("签名错误")), \
                self.assertRaisesRegex(desktop.Refused, "签名错误"):
            desktop.install(self.app, self.root)
        calls, mock = self.responses(data)
        with patch.object(desktop, "resolve", return_value=pkg) as resolve, mock:
            desktop.install(self.app, self.root)
            resolve.assert_called_once()
        self.assertEqual(calls, [(98, len(data)-1)])
        self.assertFalse(cache.exists())
        self.assertTrue((self.dest / "launch").exists())

    def test_rename_failure_keeps_verified_bytes_and_rechecks_them_on_retry(self):
        pkg, data = self.package()
        calls, mock = self.responses(data)
        with patch.object(desktop, "resolve", return_value=pkg) as resolve, mock:
            with patch.object(os, "rename", side_effect=OSError("full")), self.assertRaises(OSError):
                desktop.install(self.app, self.root)
            self.assertFalse(self.dest.exists())
            self.assertFalse(list(self.root.glob(".stage-*")))
            desktop.install(self.app, self.root)
            self.assertEqual(resolve.call_count, 2)
        self.assertEqual(calls, [(0, len(data)-1)])
        self.assertTrue((self.dest / "launch").exists())
        self.assertFalse(list(self.root.glob(".resume-*")))

    def test_changed_signed_identity_never_reuses_old_bytes(self):
        pkg, data = self.package()
        original = self.root / "independent"
        original.write_text("keep")
        def short(start, header, body):
            return (28, header, body[:8]) if start == 0 else (7, "000\n\n\n", b"")
        # Alternate with the same baseline so each transition changes one field.
        baseline = ("amd64", pkg)
        identities = [baseline]
        for changed in [pkg._replace(version="2.0.0"), pkg._replace(digest="0"*64),
                        pkg._replace(url=pkg.url+"2"), pkg._replace(size=pkg.size+1)]:
            identities.extend([("amd64", changed), baseline])
        identities.append(("arm64", pkg))
        for arch, different in identities:
            calls, mock = self.responses(data.ljust(different.size, b"0"), short)
            with patch.object(desktop, "architecture", return_value=arch), \
                    patch.object(desktop, "resolve", return_value=different), mock, \
                    patch.object(desktop, "ATTEMPTS", 1), self.assertRaises(desktop.Refused):
                desktop.install(self.app, self.root)
            self.assertEqual(calls[0][0], 0)
            self.assertEqual(len(list(self.root.glob(".resume-*"))), 1)
        self.assertEqual(original.read_text(), "keep")

    def test_resume_rejects_links_and_restarts_after_corruption(self):
        pkg, data = self.package()
        sentinel = self.root / "keep"
        sentinel.write_text("keep")
        def short(start, header, body):
            return (28, header, body[:9]) if start == 0 else (7, "000\n\n\n", b"")
        calls, mock = self.responses(data, short)
        with patch.object(desktop, "resolve", return_value=pkg), mock, \
                patch.object(desktop, "ATTEMPTS", 1), self.assertRaises(desktop.Refused):
            desktop.install(self.app, self.root)
        cache, = self.root.glob(".resume-*")
        part, = cache.iterdir()
        part.unlink()
        part.symlink_to(sentinel)
        with patch.object(desktop, "resolve", return_value=pkg), self.assertRaises(desktop.Refused):
            desktop.install(self.app, self.root)
        self.assertEqual(sentinel.read_text(), "keep")
        part.unlink()
        part.write_bytes(b"corrupt")
        calls, mock = self.responses(data)
        with patch.object(desktop, "resolve", return_value=pkg), mock, \
                self.assertRaisesRegex(desktop.Refused, "摘要"):
            desktop.install(self.app, self.root)
        self.assertFalse(cache.exists())
        self.assertFalse(self.dest.exists())
        calls, mock = self.responses(data)
        with patch.object(desktop, "resolve", return_value=pkg), mock:
            desktop.install(self.app, self.root)
        self.assertEqual(calls[0][0], 0)

    def test_write_error_does_not_retry_or_consume_unwritten_bytes(self):
        pkg, data = self.package()
        def disk_full(start, header, body):
            return (28 if start == 0 else 23), header, body[:81]
        calls, mock = self.responses(data, disk_full)
        with patch.object(desktop, "resolve", return_value=pkg), mock, \
                patch.object(desktop, "ATTEMPTS", 2), self.assertRaisesRegex(desktop.Refused, "写入"):
            desktop.install(self.app, self.root)
        self.assertEqual(calls, [(0, len(data)-1), (81, len(data)-1)])
        self.assertFalse(self.dest.exists())
        part, = self.root.glob(".resume-*/0")
        self.assertEqual(part.read_bytes(), data[:81])
        self.assertFalse(list(self.root.glob(".stage-*")))

    def test_metadata_write_error_is_not_a_network_error(self):
        with patch.object(subprocess, "run", return_value=subprocess.CompletedProcess([], 23)), \
                self.assertRaisesRegex(desktop.Refused, "写入"):
            desktop.metadata_download("https://example.invalid/Release", self.root / "Release", 65536)

    def test_no_progress_stops_after_five_requests_and_backoff_is_bounded(self):
        pkg, data = self.package()
        calls, mock = self.responses(data, lambda *args: (28, "000\n\n\n", b""))
        with patch.object(desktop, "resolve", return_value=pkg), mock, \
                patch.object(desktop, "threading") as threads, self.assertRaisesRegex(desktop.Refused, "超时"):
            stopped = threads.Event.return_value
            stopped.is_set.return_value = False
            desktop.install(self.app, self.root)
        self.assertEqual(calls, [(0, len(data)-1)] * 5)
        self.assertEqual([c.args[0] for c in stopped.wait.call_args_list], [1, 2, 4, 8])
        self.assertFalse(self.dest.exists())

    def test_deadline_does_not_send_or_publish_another_request(self):
        pkg, data = self.package()
        calls, mock = self.responses(data)
        with patch.object(desktop, "resolve", return_value=pkg), mock, \
                patch.object(desktop, "DOWNLOAD_SECONDS", 0), self.assertRaisesRegex(desktop.Refused, "续传"):
            desktop.install(self.app, self.root)
        self.assertEqual(calls, [])
        self.assertFalse(self.dest.exists())

    def test_request_propagates_a_signature_failure_as_a_specific_install_error(self):
        with patch("socket.socket") as channel, patch.object(sys, "argv", ["request", self.app]):
            conn = channel.return_value.__enter__.return_value
            reply = conn.makefile.return_value.readline
            for msg in ("软件包签名校验失败", "ready chatgpt", ""):
                reply.return_value = msg.encode() + b"\n"
                with self.assertRaisesRegex(SystemExit, "^creance: " + msg):
                    runpy.run_path(str(Path(desktop.__file__).with_name("request")))

    def test_worker_update_returns_rechecked_version_pair(self):
        first = self.fresh_install()
        new, content = self.package("20.1.1")
        with patch.object(desktop, "ROOT", self.root), patch("socket.socket") as channel, \
                patch.object(desktop, "resolve", return_value=new), self.responses(content)[1]:
            conn = channel.return_value.__enter__.return_value
            receive = conn.makefile.return_value.readline
            receive.return_value = b"update claude-desktop\n"
            desktop.serve()
            expected = f"updated {self.app} {first.version} {new.version}\n".encode()
            conn.sendall.assert_called_once_with(expected)
            for line in (b"update claude-desktop other\n", b"update ../other\n", b"update claude-desktop"):
                receive.return_value = line
                desktop.serve()
                self.assertFalse(conn.sendall.call_args.args[0].startswith((b"ready ", b"updated ")))

    def test_opencode_requires_runtime_loaded_x11_library_before_download(self):
        with patch("ctypes.CDLL", side_effect=OSError("missing")) as load, \
                patch.object(desktop, "resolve", side_effect=AssertionError("network")):
            with self.assertRaisesRegex(desktop.Refused, "X11"):
                desktop.install("opencode-desktop", self.root)
            load.assert_called_once_with("libxkbcommon-x11.so.0")
        self.assertFalse((self.root / "opencode-desktop").exists())

    def test_busy_install_leaves_in_progress_staging_alone(self):
        active = self.root / ".stage-active"
        active.mkdir()
        partial = active / "partial.deb"
        partial.write_text("in progress")
        with (self.root / ".lock").open("a") as lock, patch.object(desktop, "resolve") as resolve:
            desktop.fcntl.flock(lock, desktop.fcntl.LOCK_EX | desktop.fcntl.LOCK_NB)
            with self.assertRaisesRegex(desktop.Refused, "仍在进行"):
                desktop.install(self.app, self.root)
            resolve.assert_not_called()
            self.assertEqual(partial.read_text(), "in progress")

    def test_existing_required_file_cannot_be_a_symlink(self):
        program = self.dest / self.name
        program.parent.mkdir(parents=True)
        program.symlink_to("/bin/true")
        (self.dest / "launch").symlink_to(self.name)
        with patch.object(desktop, "resolve", side_effect=AssertionError("network")):
            with self.assertRaisesRegex(desktop.Refused, "不完整"):
                desktop.install(self.app, self.root)
            self.assertEqual(os.readlink(program), "/bin/true")

    def test_storage_failure_before_publish_preserves_other_installations(self):
        pkg, data = self.package()
        other = self.root / "chatgpt"
        other.mkdir()
        (other / "untouched").write_text("keep")
        with patch.object(desktop, "resolve", return_value=pkg), \
                patch.object(desktop, "assemble_package", side_effect=lambda pkg, path, *args: path.write_bytes(data)), \
                patch.object(desktop.os, "fsync", side_effect=OSError("I/O failed")):
            with self.assertRaises(OSError):
                desktop.install(self.app, self.root)
        self.assertFalse(self.dest.exists())
        self.assertFalse(list(self.root.glob(".stage-*")))
        self.assertEqual((other / "untouched").read_text(), "keep")

    def test_unrelated_or_dangling_paths_are_never_replaced(self):
        original = self.root/"untouched"
        original.write_text("keep")
        with patch.object(desktop, "resolve", side_effect=AssertionError("network")):
            for target in (original, self.root/"missing"):
                self.dest.symlink_to(target)
                with self.assertRaises(desktop.Refused):
                    desktop.install(self.app,self.root)
                self.assertEqual(os.readlink(self.dest),str(target))
                self.dest.unlink()
            self.dest.mkdir()
            with self.assertRaises(desktop.Refused):
                desktop.install(self.app,self.root)
            self.assertEqual(original.read_text(),"keep")
            for bad in ("../other","kiro","opencode","antigravity", "https://example.invalid"):
                with self.assertRaises(desktop.Refused):
                    desktop.install(bad,self.root)


if __name__ == "__main__":
    unittest.main()
