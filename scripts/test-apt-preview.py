"""Exercise the packaged preview protocol with isolated package metadata."""
from pathlib import Path
import subprocess
import tempfile
import unittest

PLAN = Path(__file__).with_name("plan-apt-upgrade.sh").resolve()


class Preview(unittest.TestCase):
    def test_summary_never_exposes_raw_policy_or_proposes_extra_changes(self):
        with tempfile.TemporaryDirectory() as scratch:
            d = Path(scratch)
            (d / "apt-cache").write_text("""#!/bin/sh
echo "creance:
  Installed: $OLD
  Candidate: $NEW
  Version table:
    500 https://example.invalid/private-path"
""")
            (d / "apt-get").write_text("""#!/bin/sh
[ "$*" = "--simulate --no-remove --only-upgrade install creance:amd64=$NEW" ] || exit 2
touch checked
echo "Inst creance [$OLD] ($NEW Creance:stable [amd64])"
echo "$EXTRA"
""")
            for f in d.iterdir():
                f.chmod(0o755)
            for old, new, extra, expected in (
                ("0.9.0", "0.10.0", "", "upgrade 0.9.0 0.10.0"),
                ("0.10.0", "0.10.0", "", "unchanged 0.10.0 0.10.0"),
                ("0.10.1", "0.10.0", "", "unchanged 0.10.1 0.10.0"),
                ("0.9.0", "0.10.0", "Inst unexpected (1.0)", None),
                ("0.9.0", "0.10.0", "Remv unexpected [1.0]", None),
                ("(none)", "0.10.0", "", None),
                ("0.9.0", "(none)", "", None),
            ):
                with self.subTest(old=old, new=new, extra=extra):
                    (d / "checked").unlink(missing_ok=True)
                    r = subprocess.run(["sh", PLAN, "--summary"], cwd=d, text=True,
                        capture_output=True, env=dict(PATH=str(d)+":/usr/bin:/bin",
                        OLD=old, NEW=new, EXTRA=extra))
                    self.assertNotIn("private-path", r.stdout)
                    self.assertEqual(r.returncode == 0, expected is not None)
                    self.assertEqual(r.stdout.strip(), expected or "")
                    self.assertEqual((d / "checked").exists(), bool(extra) or old=="0.9.0" and new=="0.10.0")


if __name__ == "__main__":
    unittest.main()
