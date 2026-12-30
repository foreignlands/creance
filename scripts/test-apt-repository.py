#!/usr/bin/env python3
"""Offline Linux release test. All keys, sources, lists and debs live under /tmp."""
import hashlib
import os
import shutil
import subprocess
import sys
import tempfile
import tomllib
import unittest
from datetime import timedelta
from email.parser import Parser
from email.utils import parsedate_to_datetime
from pathlib import Path


BUILD = Path(__file__).with_name("build-apt-repository.py").resolve()
PAGES = BUILD.with_name("prepare-apt-pages.py")
KEYRING = "creance-archive-keyring.gpg"
ORIGIN = "https://foreignlands.github.io/creance-apt/"


class Repository(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory(prefix="creance-apt-", dir="/tmp")
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        self.repo = self.root / "repository"
        keys = self.root / "signing"
        keys.mkdir(mode=0o700)
        self.env = dict(PATH="/usr/bin:/bin", HOME=str(self.root), LC_ALL="C",
                        TMPDIR=str(self.root), GNUPGHOME=str(keys),
                        DPKG_ADMINDIR=str(self.root / "dpkg"))
        (self.root / "dpkg").mkdir()
        self.addCleanup(self.command, "gpgconf", "--kill", "gpg-agent")
        cargo = tomllib.loads((BUILD.parents[1] / "Cargo.toml").read_text())
        self.version = cargo["workspace"]["package"]["version"]
        self.deb = self.root / "fixture.deb"
        self.package()

    def command(self, *args, fail=False, cwd=None, env=None):
        result = subprocess.run(args, cwd=cwd or self.root, env=env or self.env,
                                stdout=subprocess.PIPE, stderr=subprocess.STDOUT,
                                text=True, timeout=30)
        self.assertEqual(result.returncode != 0, fail, f"{args[0]}: {result.stdout}")
        return result.stdout

    def package(self, name="creance", arch="amd64", version=None):
        tree = self.root / "fixture"
        control = tree / "DEBIAN/control"
        control.parent.mkdir(parents=True, exist_ok=True)
        control.parent.chmod(0o755)
        control.write_text(f"Package: {name}\nArchitecture: {arch}\nVersion: {version or self.version}\n"
                           "Depends: fixture-runtime\nMaintainer: Test <test@example.invalid>\nDescription: offline test\n")
        self.command("dpkg-deb", "--build", "--root-owner-group", tree, self.deb)

    def key(self, label):
        uid = f"{label} <{label}@example.invalid>"
        self.command("gpg", "--batch", "--pinentry-mode", "loopback", "--passphrase", "",
                     "--quick-generate-key", uid, "ed25519", "sign", "1d")
        keys = self.command("gpg", "--batch", "--with-colons", "--list-keys", uid)
        fingerprint = next(line.split(":")[9] for line in keys.splitlines() if line.startswith("fpr:"))
        ring = self.root / (label + ".gpg")
        self.command("gpg", "--batch", "--output", ring, "--export", fingerprint)
        return fingerprint, ring

    def build(self, signer, error=None, env=None, digest=None, previous=None, script=BUILD):
        if digest is None:
            digest = hashlib.sha256(self.deb.read_bytes()).hexdigest()
        mode = ("--initial",) if previous is None else ("--previous", *previous)
        output = self.command(sys.executable, "-IB", script, self.deb, digest, signer, self.repo, *mode,
                              fail=error is not None, env=env)
        if error:
            self.assertIn(error, output)
        else:
            signed = self.repo / "dists/stable/InRelease"
            self.assertIn(hashlib.sha256(signed.read_bytes()).hexdigest(), output)

    def test_renew_pinned_bytes_only_and_reconcile_ambiguous_github_writes(self):
        import runpy
        from unittest.mock import patch
        from datetime import datetime, timezone
        import time
        from contextlib import chdir
        signer, _ = self.key("room")
        self.build(signer)
        renew = runpy.run_path(str(BUILD.with_name("renew-apt.py")))["renew"]
        release = self.repo / "dists/stable/InRelease"
        original = remote = release.read_bytes()
        pin = hashlib.sha256(remote).hexdigest()
        writes = []

        def put(previous, next_release):
            nonlocal remote
            self.assertEqual(previous, remote)
            writes.append(next_release)
            remote = next_release
            raise TimeoutError("lost response")

        now = datetime.now(timezone.utc)
        with patch.dict(os.environ, self.env), chdir(self.root):
            def check(when, seen=None):
                return renew(self.repo, pin, signer, when, lambda: remote if seen is None else seen,
                             put, lambda: b"fixture")
            self.assertEqual(check(now), pin)
            with self.assertRaises(SystemExit):
                check(now, b"unexpected")
            with self.assertRaises(SystemExit):
                check(now + timedelta(days=4), b"different")
            self.assertEqual(writes, [])
            # GnuPG emits second-resolution signatures.
            time.sleep(1.05)
            with self.assertRaises(TimeoutError):
                check(now + timedelta(days=4))
            self.assertEqual(len(writes), 1)
            new_pin = hashlib.sha256(remote).hexdigest()
            self.assertNotEqual(pin, new_pin)
            self.assertEqual(check(datetime.now(timezone.utc)), new_pin)
            self.assertEqual(len(writes), 1)
            with self.assertRaises(SystemExit):
                check(now, release.read_bytes())
            self.assertEqual(release.read_bytes(), original)
            (self.repo / "dists/stable/main/binary-amd64/Packages").write_bytes(b"tamper")
            with self.assertRaises(SystemExit):
                check(now + timedelta(days=4))
            self.assertEqual(len(writes), 1)

    def test_recovery_when_an_interrupted_renewal_expires(self):
        import runpy
        from unittest.mock import patch
        from datetime import datetime, timezone
        from contextlib import chdir

        signer, _ = self.key("offline")
        self.build(signer)
        mod = runpy.run_path(str(BUILD.with_name("renew-apt.py")))
        renew = mod["renew"]
        original = (self.repo / "dists/stable/InRelease").read_bytes()
        pin = hashlib.sha256(original).hexdigest()
        start = datetime.now(timezone.utc)
        # The GPG clock is real. Advance the Release dates and client clock together.
        for delivered in (False, True):
            trial = self.root / str(delivered)
            trial.mkdir()
            remote, calls = [original], []

            def put(old, data):
                self.assertEqual(old, remote[0])
                calls.append(data)
                if delivered or len(calls) > 1:
                    remote[0] = data
                if len(calls) == 1:
                    raise TimeoutError

            def tick(days):
                now = start + timedelta(days=days)
                class Clock:
                    @staticmethod
                    def now(zone):
                        return now
                with patch.dict(mod["repo"]["sign_release"].__globals__, datetime=Clock):
                    return renew(self.repo, pin, signer, now, lambda: remote[0], put, lambda: b"fixture")
            with self.subTest(delivered=delivered), patch.dict(os.environ, self.env), chdir(trial):
                with self.assertRaises(TimeoutError):
                    tick(4)
                result = tick(13)
                self.assertEqual(len(calls), 2)
                self.assertNotEqual(calls[0], calls[1])
                self.assertEqual(result, hashlib.sha256(remote[0]).hexdigest())
                self.assertEqual(tick(14), result)
                self.assertEqual(len(calls), 2)

    def test_must_choose_initial_or_previous(self):
        signer, _ = self.key("publisher")
        digest = hashlib.sha256(self.deb.read_bytes()).hexdigest()
        output = self.command(sys.executable, "-IB", BUILD, self.deb, digest, signer, self.repo, fail=True)
        self.assertIn("--initial", output)
        self.command(sys.executable, "-IB", BUILD, self.deb, digest, signer, self.repo,
                     "--previous", self.root, digest, "--initial", fail=True)
        self.assertFalse(self.repo.exists())

    def test_refresh_and_version_progression(self):
        signer, _ = self.key("publisher")
        self.build(signer)
        first = self.repo
        pin = hashlib.sha256((first / "dists/stable/InRelease").read_bytes()).hexdigest()
        self.repo = self.root / "refreshed"
        # A refresh should not regenerate Packages with a different dpkg build.
        tool = self.root / "dpkg-scanpackages"
        tool.write_text("#!/bin/sh\nexit 37\n")
        tool.chmod(0o755)
        env = dict(self.env, PATH=f"{self.root}:{self.env['PATH']}")
        self.build(signer, previous=(first, pin), env=env)
        index = "dists/stable/main/binary-amd64/Packages"
        self.assertEqual((first / index).read_bytes(), (self.repo / index).read_bytes())
        self.repo = self.root / "changed"
        (self.root / "fixture/payload").write_text("changed with independent approval")
        self.package()
        self.build(signer, "same version", previous=(first, pin))
        self.assertFalse(self.repo.exists())
        self.next_release(signer, first, pin)
        newer = self.repo
        new_pin = hashlib.sha256((newer / "dists/stable/InRelease").read_bytes()).hexdigest()
        self.repo = self.root / "rollback"
        self.package()
        self.build(signer, "downgrade", previous=(newer, new_pin))
        self.assertFalse(self.repo.exists())
        self.assertEqual(hashlib.sha256((first / "dists/stable/InRelease").read_bytes()).hexdigest(), pin)

    def next_release(self, signer, first, pin):
        # Use an independent source tree, leaving our manifests untouched.
        script = self.root / "next/scripts" / BUILD.name
        script.parent.mkdir(parents=True)
        shutil.copyfile(BUILD, script)
        version = self.version.split(".")
        version[2] = str(int(version[2]) + 1)
        next_version = ".".join(version)
        (script.parents[1] / "Cargo.toml").write_text(f'[workspace.package]\nversion = "{next_version}"\n')
        self.package(version=next_version)
        self.build(signer, previous=(first, pin), script=script)
        return next_version

    def pages(self, signer, dest, previous=None, error=None):
        pin = hashlib.sha256((self.repo / "dists/stable/InRelease").read_bytes()).hexdigest()
        mode = ("--initial",) if previous is None else ("--previous", *previous)
        result = self.command(sys.executable, "-IB", PAGES, self.repo, pin, signer, dest, *mode,
                              fail=error is not None)
        if error:
            self.assertIn(error, result)
            self.assertFalse(dest.exists())

    def test_pages_public_allowlist_and_retention(self):
        primary, _ = self.key("publisher")
        self.command("gpg", "--batch", "--pinentry-mode", "loopback", "--passphrase", "",
                     "--quick-add-key", primary, "ed25519", "sign", "1d")
        keys = self.command("gpg", "--batch", "--with-colons", "--list-keys", primary)
        signer = [line.split(":")[9] for line in keys.splitlines() if line.startswith("fpr:")][-1]
        self.assertNotEqual(signer, primary)
        self.build(signer)
        first = self.repo
        pin = hashlib.sha256((first / "dists/stable/InRelease").read_bytes()).hexdigest()
        public = self.root / "pages"
        self.pages(signer, public)
        files = {str(p.relative_to(public)) for p in public.rglob("*") if p.is_file()}
        pool = "pool/main/c/creance"
        self.assertEqual((public / "creance.pref").read_text(),
                         "Package: creance\nPin: origin foreignlands.github.io\nPin-Priority: 100\n\n"
                         "Package: *\nPin: origin foreignlands.github.io\nPin-Priority: -1\n")
        expected = {".nojekyll", KEYRING, "creance.pref", "creance.sources", f"{pool}/creance_{self.version}_amd64.deb",
                    "dists/stable/InRelease", "dists/stable/main/binary-amd64/Packages",
                    "dists/stable/main/binary-amd64/Packages.gz"}
        self.assertEqual(files, expected)
        self.assertTrue(all(not p.is_symlink() for p in public.rglob("*")))
        self.command("gpgv", "--keyring", public / KEYRING, public / "dists/stable/InRelease")
        keys = self.command("gpg", "--batch", "--with-colons", "--show-keys", public / KEYRING)
        self.assertIn(signer, keys)
        self.assertIn(f"Signed-By: /etc/apt/keyrings/{KEYRING} {signer}!",
                      (public / "creance.sources").read_text())
        self.assertFalse(any(row.startswith(("sec:", "ssb:")) for row in keys.splitlines()))
        self.repo = public
        self.check_apt(public / KEYRING, pages=True)
        self.repo = self.root / "next-release"
        new_version = self.next_release(signer, first, pin)
        updated = self.root / "updated"
        self.pages(signer, updated, (first, pin))
        expected.add(f"{pool}/creance_{new_version}_amd64.deb")
        self.assertEqual({str(p.relative_to(updated)) for p in updated.rglob("*") if p.is_file()}, expected)
        self.assertEqual(next(first.glob("pool/**/*.deb")).read_bytes(),
                         (updated / pool / f"creance_{self.version}_amd64.deb").read_bytes())
        self.repo = first
        self.pages(signer, self.root / "duplicate", (first, pin), error="older version")

    def test_pages_refuses_untrusted_or_nonpublic_inputs(self):
        signer, _ = self.key("publisher")
        another, _ = self.key("another")
        self.build(signer)
        dest = self.root / "pages"
        self.pages(another, dest, error="signing key")
        unknown = self.repo / "dists/stable/publisher-private-file"
        unknown.write_text("not for public release")
        self.pages(signer, dest, error="unexpected")
        unknown.unlink()
        unknown.symlink_to(self.deb)
        self.pages(signer, dest, error="unexpected")
        unknown.unlink()
        pool = next(self.repo.glob("pool/**/*.deb"))
        with pool.open("r+b") as f:
            f.truncate(100 * 1024 * 1024 + 1)
        self.pages(signer, dest, error="oversized")

    def test_previous_snapshot_must_match_the_approved_signed_chain(self):
        signer, _ = self.key("publisher")
        another, _ = self.key("another")
        self.build(signer)
        first = self.repo
        release = first / "dists/stable/InRelease"
        pin = hashlib.sha256(release.read_bytes()).hexdigest()
        self.repo = self.root / "second"
        self.build(signer, "previous InRelease", previous=(first, "0" * 64))
        self.build(another, "signing key", previous=(first, pin))
        original = release.read_bytes()
        release.write_bytes(original.replace(b"Origin: Creance", b"Origin: changed"))
        self.build(signer, "signature", previous=(first, hashlib.sha256(release.read_bytes()).hexdigest()))
        release.write_bytes(original)
        index = first / "dists/stable/main/binary-amd64/Packages"
        for path in (index, index.with_name("Packages.gz"), next(first.glob("pool/**/*.deb"))):
            original = path.read_bytes()
            path.write_bytes(b"x" * len(original))
            self.build(signer, "previous", previous=(first, pin))
            path.write_bytes(original)
        original = index.read_bytes()
        index.write_bytes(b"x" * (1024 * 1024 + 1))
        self.build(signer, "previous", previous=(first, pin))
        index.write_bytes(original)
        alias = self.root / "alias"
        alias.symlink_to(first, target_is_directory=True)
        self.build(signer, "previous", previous=(alias, pin))
        self.assertFalse(self.repo.exists())
        self.repo = first / "nested"
        self.build(signer, "inside", previous=(first, pin))
        self.assertFalse(self.repo.exists())

    def test_signed_update_and_tampering(self):
        _, wrong = self.key("wrong")
        signer, trusted = self.key("trusted")
        self.build(signer)
        release = self.repo / "dists/stable/InRelease"
        index = self.repo / "dists/stable/main/binary-amd64/Packages"
        data = Parser().parsestr(release.read_text().split("\n\n", 1)[1])
        self.assertEqual(parsedate_to_datetime(data["Valid-Until"]) -
                         parsedate_to_datetime(data["Date"]), timedelta(days=7))
        package = Parser().parsestr(index.read_text())
        self.assertEqual([package[k] for k in ("Package", "Architecture", "Version")],
                         ["creance", "amd64", self.version])
        self.assertEqual(package["SHA256"], hashlib.sha256(self.deb.read_bytes()).hexdigest())
        pool = self.repo / package["Filename"]
        self.assertTrue(pool.resolve().is_relative_to(self.repo / "pool"))
        self.assertEqual(pool.read_bytes(), self.deb.read_bytes())
        self.check_apt(wrong, bad_release=True)
        self.check_apt(trusted)
        signed = release.read_bytes()
        release.write_bytes(signed.replace(b"Origin: Creance", b"Origin: changed"))
        self.check_apt(trusted, bad_release=True)
        # An authentic but stale mirror must not be reported as up-to-date.
        plain = signed.split(b"\n\n", 1)[1].split(b"-----BEGIN PGP SIGNATURE-----")[0]
        expired = self.root / "expired"
        expired.write_bytes(plain.replace(data["Valid-Until"].encode(), b"Sat, 01 Jan 2000 00:00:00 GMT"))
        self.command("gpg", "--batch", "--yes", "--local-user", signer + "!",
                     "--output", release, "--clearsign", expired)
        self.check_apt(trusted, bad_release=True, reason="expired")
        self.pages(signer, self.root / "expired-pages", error="expired")
        # The last signed record is still the version floor when renewing after expiry.
        expired_repo = self.repo
        self.repo = self.root / "renewed"
        self.build(signer, previous=(expired_repo, hashlib.sha256(release.read_bytes()).hexdigest()))
        self.pages(signer, self.root / "renewed-pages")
        self.repo = expired_repo
        release.write_bytes(signed)
        pool.write_bytes(b"x" * pool.stat().st_size)
        self.check_apt(trusted, bad_deb=True)
        pool.write_bytes(self.deb.read_bytes())
        for path in index.parent.glob("Packages*"):
            path.write_bytes(b"x" * path.stat().st_size)
        self.check_apt(trusted, bad_release=True)

    def check_apt(self, ring, *, bad_release=False, bad_deb=False, reason=None, pages=False):
        # APT_CONFIG is read *before* apt.conf.d. Isolate the latter too:
        # otherwise even a file: test can accidentally run system update hooks.
        state = Path(tempfile.mkdtemp(dir=self.root))
        for sub in ("etc/apt.conf.d", "etc/sources.list.d", "etc/preferences.d",
                    "lists/partial", "cache/archives/partial"):
            (state / sub).mkdir(parents=True)
        (state / "status").touch()
        if pages:
            source = (self.repo / "creance.sources").read_text()
            self.assertIn(f"URIs: {ORIGIN}\n", source)
            self.assertIn(f"Signed-By: /etc/apt/keyrings/{KEYRING}", source)
            local = source.replace(ORIGIN, self.repo.as_uri() + "/")
            self.assertNotIn("https:", local)
            (state / "etc/sources.list.d/creance.sources").write_text(
                local.replace(f"/etc/apt/keyrings/{KEYRING}", str(ring)))
        else:
            (state / "etc/sources.list").write_text(
                f"deb [arch=amd64 signed-by={ring}] {self.repo.as_uri()} stable main\n")
        conf = state / "apt.conf"
        conf.write_text(f"""Dir::Etc "{state}/etc";
Dir::State "{state}";
Dir::State::status "{state}/status";
Dir::Cache "{state}/cache";
Dir::Log "{state}";
APT::Architecture "amd64";
Acquire::Languages "none";
Acquire::Retries "0";
""")
        env = dict(self.env, APT_CONFIG=str(conf))
        output = self.command("apt-get", "--error-on=any", "update", env=env, fail=bad_release)
        if reason:
            self.assertIn(reason, output)
        policy = self.command("apt-cache", "policy", "creance", env=env)
        if bad_release:
            self.assertNotIn(f"Candidate: {self.version}", policy)
            return
        self.assertIn(f"Candidate: {self.version}\n", policy)
        self.assertIn(str(self.repo), policy)
        result = self.command("apt-get", "download", "creance", cwd=state, env=env, fail=bad_deb)
        if bad_deb:
            self.assertIn("Hash Sum mismatch", result)
        else:
            print(policy.strip(), flush=True)
            self.assertEqual(next(state.glob("*.deb")).read_bytes(), self.deb.read_bytes())
            preview = BUILD.with_name("plan-apt-upgrade.sh")
            # User-directory installs do not have a dpkg record.
            missing = self.command("sh", preview, env=env, fail=True)
            self.assertIn("no installed creance deb", missing)
            # Only simulate dpkg selection; never install even a test package.
            # Identical version, different Depends can cause APT to reinstall.
            for installed, drift in (("0.0.1", False), (self.version, False),
                                     (self.version, True), ("999.0.0", False)):
                dep = "" if drift else "Depends: fixture-runtime\n"
                (state / "status").write_text(
                    "Package: fixture-runtime\nStatus: install ok installed\nArchitecture: amd64\n"
                    "Version: 1\nDescription: local library\n\n"
                    "Package: creance\nStatus: install ok installed\nArchitecture: amd64\n"
                    f"Version: {installed}\n{dep}Description: previous installation\n\n")
                plan = self.command("sh", preview, env=env)
                changes = [line for line in plan.splitlines() if line.startswith("Inst ")]
                if installed == "0.0.1":
                    self.assertEqual(len(changes), 1)
                    self.assertIn(f"Inst creance [{installed}] ({self.version} ", changes[0])
                else:
                    self.assertIn("No newer candidate", plan)
                    self.assertEqual(changes, [])

    def test_no_clobber_and_rejected_inputs(self):
        signer, _ = self.key("signer")
        self.repo.mkdir()
        self.build(signer, "already exists")
        self.assertEqual(list(self.repo.iterdir()), [])
        self.repo.rmdir()
        self.repo.symlink_to("missing")
        self.build(signer, "already exists")
        self.assertTrue(self.repo.is_symlink())
        self.repo.unlink()
        alias = self.root / "alias"
        alias.symlink_to(self.root)
        self.repo = alias / "repository"
        self.build(signer, "symlink")
        self.repo = self.root / "repository"
        self.assertFalse(self.repo.exists())
        before = set(self.root.iterdir())
        self.build(signer[-16:], "fingerprint")
        self.build("A" * 40, "signing failed")
        self.build(signer, "GNUPGHOME", env={k: v for k, v in self.env.items() if k != "GNUPGHOME"})
        # An alternate build can have the exact same identity and version.
        approved = hashlib.sha256(self.deb.read_bytes()).hexdigest()
        (self.root / "fixture/payload").write_text("a different build")
        self.package()
        self.assertNotEqual(hashlib.sha256(self.deb.read_bytes()).hexdigest(), approved)
        output = self.command(sys.executable, "-IB", BUILD, self.deb, signer, self.repo, fail=True)
        self.assertIn("EXPECTED_SHA256", output)
        self.build(signer, "EXPECTED_SHA256", digest=approved[:63])
        self.build(signer, "SHA256 mismatch", digest=approved)
        self.assertFalse(self.repo.exists())
        for field in (dict(name="other"), dict(arch="arm64"), dict(version="999.0.0")):
            self.package(**field)
            self.build(signer, "unexpected package")
        self.assertEqual(set(self.root.iterdir()), before)


if __name__ == "__main__":
    os.umask(0o077)
    unittest.main(verbosity=2)
