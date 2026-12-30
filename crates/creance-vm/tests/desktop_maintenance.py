"""Offline fixtures only. No root, mounts, systemd or live guest needed."""
import hashlib
from types import ModuleType
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch

SRC = Path(__file__).resolve().parents[1] / "src/desktop"
kit = ModuleType("maintenance")
script = (SRC / "maintenance.py").read_text().replace("# @SERVICE_READ@", (SRC / "service_read.py").read_text())
exec(compile(script, "kit.py", "exec"), kit.__dict__)


def digest(data):
    return hashlib.sha256(data).hexdigest()


class OfflineService(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.root = Path(self.tmp.name)
        self.live = self.root / "usr/local/lib/creance-desktop"
        self.live.mkdir(parents=True)
        self.other = self.live.with_name(".creance-desktop.rollback")
        self.old = b"fixture worker\n"
        self.request = b"fixture client\n"
        self.setup = (SRC / "setup.sh").read_text()
        for key, filename in (("INSTALLER","installer.py"), ("REQUEST","request"), ("TRUST","trust.json")):
            self.setup = self.setup.replace(f"@{key}@", (SRC / filename).read_text())
        for tag, path in (("SOCKET", "creance-desktop.socket"), ("SERVICE", "creance-desktop@.service"),
                          ("DESKTOP_ARMOR", "../../apparmor.d/creance-desktops")):
            target = self.root / "etc/systemd/system" / path
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_text(self.setup.split("<<'" + tag + "'\n")[1].split("\n" + tag + "\n")[0].replace("@SESSION@", "dev01234567") + "\n")
            target.chmod(0o644)
        passwd = self.root / "etc/passwd"
        passwd.write_bytes(b"root:x:0:0::/root:/bin/bash\n"
                           b"dev01234567:x:1000:1000::/home/dev01234567:/bin/sh\n"
                           b"creance-desktop:x:990:990::/nonexistent:/usr/sbin/nologin\n")
        passwd.chmod(0o644)
        for path in self.root.rglob("*"):
            if path.is_dir():
                path.chmod(0o755)
        self.app = self.root / "var/lib/creance-desktops/claude-desktop"
        self.app.mkdir(parents=True)
        (self.app / "launch").write_bytes(b"existing application")
        (self.root / "home").mkdir()
        (self.root / "home/data").write_text("retain")
        for name, data in (("installer.py", self.old), ("request", self.request),
                            ("trust.json", (SRC / "trust.json").read_bytes() + b"\n")):
            file = self.live / name
            file.write_bytes(data)
            file.chmod(0o755 if name == "request" else 0o644)
        self.original = self.live.stat().st_ino
        for target, value in (("OWNER", os.getuid()), ("LEGACY", {(digest(self.old),digest(self.request))})):
            replacement = patch.object(kit, target, value)
            replacement.start()
            self.addCleanup(replacement.stop)

    def maintain(self, action):
        return kit.maintain(self.root, action, self.setup)

    def test_upgrade_replay_and_rollback_preserve_real_directories(self):
        self.assertEqual(self.maintain("check"), "legacy")
        self.assertFalse(self.other.exists())
        self.assertEqual(self.maintain("upgrade"), "current")
        self.assertEqual(self.other.stat().st_ino, self.original)
        self.assertEqual(os.readlink(self.live / "update-v1"), "request")
        for name in ("installer.py", "request", "trust.json"):
            self.assertEqual((self.live / name).read_bytes(), (SRC / name).read_bytes()+b"\n")
        current = self.live.stat().st_ino
        self.assertEqual(self.maintain("upgrade"), "current")
        self.assertEqual(self.live.stat().st_ino, current)
        self.assertEqual(self.maintain("rollback"), "legacy")
        self.assertEqual(self.maintain("rollback"), "legacy")
        self.assertEqual(self.live.stat().st_ino, self.original)
        self.assertEqual(self.maintain("upgrade"), "current")
        self.assertEqual(self.live.stat().st_ino, current)
        self.assertEqual((self.app/"launch").read_bytes(), b"existing application")
        self.assertFalse((self.app/".creance-version").exists())
        self.assertEqual((self.root/"home/data").read_text(), "retain")

    def test_refuse_unknown_layout_drift_and_unmanaged_rollback(self):
        for file in (self.live/"installer.py", self.live/"request", self.live/"trust.json",
                     self.root/"etc/systemd/system/creance-desktop@.service",
                     self.root/"etc/systemd/system/creance-desktop.socket",
                     self.root/"etc/apparmor.d/creance-desktops"):
            original = file.read_bytes()
            file.write_bytes(original+b"# modified")
            with self.assertRaises(kit.Refused): self.maintain("upgrade")
            file.write_bytes(original)
        (self.live/"extra").touch()
        with self.assertRaises(kit.Refused): self.maintain("upgrade")
        (self.live/"extra").unlink()
        self.other.mkdir()
        with self.assertRaises(kit.Refused): self.maintain("upgrade")
        self.assertEqual(self.live.stat().st_ino, self.original)

    def test_refuse_symlinks_and_unsafe_modes(self):
        link = self.live/"update-v1"
        link.symlink_to("request")
        with self.assertRaises(kit.Refused): self.maintain("upgrade")
        link.unlink()
        (self.live/"request").chmod(0o777)
        with self.assertRaises(kit.Refused): self.maintain("upgrade")
        (self.live/"request").chmod(0o755)
        original = self.root/"usr"
        original.rename(self.root/"park")
        original.symlink_to("park")
        with self.assertRaises(kit.Refused): self.maintain("upgrade")
        self.assertFalse(self.other.exists())

    def test_refuse_untraversable_live_or_saved_directory(self):
        self.maintain("upgrade")
        before = self.live.stat().st_ino
        for path in (self.live, self.other, self.live.parent):
            with self.subTest(path=path):
                path.chmod(0o700)
                try:
                    with self.assertRaises(kit.Refused):
                        self.maintain("rollback")
                    self.assertEqual(self.live.stat().st_ino, before)
                finally:
                    path.chmod(0o755)

    def test_require_historical_session_shell(self):
        passwd = self.root / "etc/passwd"
        self.assertIn("usermod -s /bin/sh {username}", (SRC.parent / "provision.rs").read_text())
        self.assertEqual(self.maintain("check"), "legacy")
        original = passwd.read_bytes()
        for shell in (b"/bin/bash", b"/usr/sbin/nologin"):
            with self.subTest(shell=shell):
                passwd.write_bytes(original.replace(b":/bin/sh\n", b":" + shell + b"\n"))
                with self.assertRaises(kit.Refused):
                    self.maintain("upgrade")
                self.assertFalse(self.other.exists())

    def test_wrong_socket_owner_or_missing_worker_must_not_migrate(self):
        socket = self.root / "etc/systemd/system/creance-desktop.socket"
        original = socket.read_bytes()
        for name in (b"root", b"missing", b"_bad"):
            with self.subTest(name=name):
                socket.write_bytes(original.replace(b"dev01234567", name))
                with self.assertRaises(kit.Refused):
                    self.maintain("check")
        socket.write_bytes(original)
        passwd = self.root / "etc/passwd"
        passwd.write_bytes(passwd.read_bytes().replace(b"creance-desktop:", b"missing:"))
        with self.assertRaises(kit.Refused):
            self.maintain("upgrade")
        self.assertEqual(self.live.stat().st_ino, self.original)

    def test_verify_live_requires_the_session_socket_worker_and_both_active_units(self):
        from unittest.mock import Mock
        sock = Mock(st_mode=0o140600, st_uid=1000, st_ino=345)
        reply = "不支持此桌面客户端\n".encode()
        def show(command, **kw):
            self.assertEqual(command[:2], ["/usr/bin/systemctl", "show"])
            self.assertLessEqual(kw["timeout"], 5)
            unit = command[-1]
            fragment = unit.replace("@probe.", "@.")
            return ("LoadState=loaded\nNeedDaemonReload=no\nDropInPaths=\n"
                    f"FragmentPath=/etc/systemd/system/{fragment}\nActiveState=active\n")
        previous = Path.lstat
        def metadata(path):
            return sock if path == self.root / "run/creance-desktop.sock" else previous(path)
        def verify():
            return kit.verify_live(self.root, self.setup, kit.digests(kit.service_files(self.setup)))
        with patch.object(kit.os, "geteuid", return_value=1000) as uid, \
             patch.object(kit.subprocess, "check_output", side_effect=show) as systemctl, \
             patch.object(Path, "lstat", metadata), patch.object(kit.socket, "socket") as channel:
            conn = channel.return_value.__enter__.return_value
            conn.makefile.return_value.__enter__.return_value.readline.return_value = reply
            self.assertEqual(verify(), "legacy")
            conn.sendall.assert_called_once_with(b"\n")
            self.assertEqual(self.maintain("upgrade"), "current")
            self.assertEqual(verify(), "current")
            channel.reset_mock()
            uid.return_value = 0
            with self.assertRaises(kit.Refused): verify()
            uid.return_value = 1000
            for mode, owner in ((0o140660, 1000), (0o140600, 1001), (0o100600, 1000)):
                sock.st_mode, sock.st_uid = mode, owner
                with self.assertRaises(kit.Refused): verify()
            sock.st_mode, sock.st_uid = 0o140600, 1000
            for rejected, old, new in (
                    ("egress-lock.service", "ActiveState=active", "ActiveState=failed"),
                    ("creance-desktop.socket", "ActiveState=active", "ActiveState=inactive"),
                    ("creance-desktop.socket", "NeedDaemonReload=no", "NeedDaemonReload=yes"),
                    ("creance-desktop@probe.service", "DropInPaths=", "DropInPaths=/etc/change.conf"),
                    ("creance-desktop@probe.service", "LoadState=loaded", "LoadState=not-found")):
                with self.subTest(unit=rejected, bad=new):
                    def changed(cmd, **kw):
                        raw = show(cmd, **kw)
                        return raw.replace(old, new) if cmd[-1] == rejected else raw
                    systemctl.side_effect = changed
                    with self.assertRaises(kit.Refused): verify()
            systemctl.side_effect = show
            worker = self.live / "installer.py"
            old = worker.read_bytes()
            worker.write_bytes(old+b"# change")
            with self.assertRaises(kit.Refused): verify()
            worker.write_bytes(old)
            channel.assert_not_called()
            for bad in (b"", b"ready\n", reply.rstrip()):
                conn.makefile.return_value.__enter__.return_value.readline.return_value = bad
                with self.assertRaises(kit.Refused): verify()
            conn.makefile.return_value.__enter__.return_value.readline.return_value = reply
            conn.sendall.side_effect = lambda _: setattr(sock, "st_ino", 346)
            with self.assertRaises(kit.Refused): verify()

    def test_write_failure_or_busy_service_does_not_publish(self):
        with patch.object(kit.os, "fsync", side_effect=OSError("full")):
            with self.assertRaises(OSError): self.maintain("upgrade")
        self.assertEqual(list(self.live.parent.iterdir()), [self.live])
        with patch.object(kit.fcntl, "flock", side_effect=BlockingIOError):
            with self.assertRaises(BlockingIOError): self.maintain("upgrade")
        self.assertEqual(self.live.stat().st_ino, self.original)

    def test_interrupted_before_swap_retries_and_post_swap_failure_reverts(self):
        with patch.object(kit, "exchange", side_effect=OSError("unsupported")):
            with self.assertRaises(OSError): self.maintain("upgrade")
        self.assertEqual(self.live.stat().st_ino, self.original)
        real = os.fsync
        triggered = []
        def fail_once(fd):
            if self.live.stat().st_ino != self.original and not triggered:
                triggered.append(True)
                raise OSError("directory durability unknown")
            real(fd)
        with patch.object(kit.os, "fsync", side_effect=fail_once):
            with self.assertRaises(OSError): self.maintain("upgrade")
        self.assertTrue(triggered)
        self.assertEqual(self.live.stat().st_ino, self.original)
        self.assertEqual(self.maintain("upgrade"), "current")
        (self.other / "request").write_bytes(b"changed")
        with self.assertRaises(kit.Refused): self.maintain("rollback")
        self.assertTrue((self.live/"update-v1").is_symlink())


if __name__ == "__main__":
    unittest.main()
