"""Exercise the guest installer offline. Uses no system package manager state."""
import base64
import copy
import datetime
import hashlib
import os
from pathlib import Path
import runpy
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

    def package(self):
        tree = self.root / "fixture"
        exe = tree / self.name
        exe.parent.mkdir(parents=True)
        shutil.copyfile("/bin/true",exe)
        exe.chmod(0o755)
        (tree/"DEBIAN").mkdir()
        (tree/"DEBIAN/control").write_text(
            f"Package: {self.app}\nVersion: 19.56994.1\nArchitecture: {desktop.architecture()}\n"
            "Maintainer: Test <test@example.invalid>\nDescription: Test\n")
        postinst = tree/"DEBIAN/postinst"
        postinst.write_text(f"#!/bin/sh\ntouch '{self.root}/must-not-run'\n")
        postinst.chmod(0o755)
        data = self.root/"fixture.deb"
        subprocess.run(["dpkg-deb","--build",tree,data],check=True,stdout=subprocess.DEVNULL)
        content = data.read_bytes()
        pkg = desktop.Package("https://example.invalid/fixture",hashlib.sha256(content).hexdigest(),
                              len(content),"19.56994.1")
        return pkg, content

    def test_download_unpack_and_publication_failures_leave_no_live_tree(self):
        pkg, data = self.package()
        original = self.root/"untouched"
        original.write_text("keep")
        def corrupt(url, path, limit):
            path.write_bytes(bytes(len(data)))
        def good(url, path, limit):
            path.write_bytes(data)
        with patch.object(desktop,"resolve",return_value=pkg):
            with patch.object(desktop,"download",side_effect=corrupt), patch.object(desktop,"unpack") as unpack:
                with self.assertRaises(desktop.Refused):
                    desktop.install(self.app,self.root)
                unpack.assert_not_called()
            with patch.object(desktop,"download",side_effect=good):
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

    def test_package_ranges_are_bounded_complete_and_assembled_in_order(self):
        content = b"0123456789"
        pkg = desktop.Package("https://example.invalid/deb", "0" * 64, len(content), "1.0.0")
        path = self.root / "desktop.deb"
        requests = []
        def segment(url, target, limit, start):
            self.assertEqual(url, pkg.url)
            requests.append((start, limit))
            target.write_bytes(content[start:start+limit])
        with patch.object(desktop, "download", side_effect=segment):
            desktop.fetch_package(pkg, path, chunk=3)
        self.assertEqual(sorted(requests), [(0, 3), (3, 3), (6, 3), (9, 1)])
        self.assertEqual(path.read_bytes(), content)
        self.assertEqual(list(self.root.iterdir()), [path])
        path.unlink()
        def truncated(url, target, limit, start):
            target.write_bytes(b"x")
        with patch.object(desktop, "download", side_effect=truncated):
            with self.assertRaises(desktop.Refused):
                desktop.fetch_package(pkg, path, chunk=3)

    def test_request_propagates_a_signature_failure_as_a_specific_install_error(self):
        with patch("socket.socket") as channel, patch.object(sys, "argv", ["request", self.app]):
            conn = channel.return_value.__enter__.return_value
            reply = conn.makefile.return_value.readline
            for msg in ("软件包签名校验失败", "ready chatgpt", ""):
                reply.return_value = msg.encode() + b"\n"
                with self.assertRaisesRegex(SystemExit, "^creance: " + msg):
                    runpy.run_path(str(Path(desktop.__file__).with_name("request")))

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
                patch.object(desktop, "download", side_effect=lambda url, path, limit: path.write_bytes(data)), \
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
