#!/usr/bin/env python3
"""Apply the five claimed 36622ca lease-renewal mutations in a /tmp copy.

Usage: run.py /tmp/creance-mutation-audit [results-dir]
The copy is mutated and restored around each cargo test run; the source repo is
never touched. Cargo must be on PATH (use the repository toolchain env).
"""

from __future__ import annotations

import re
import subprocess
import sys
from pathlib import Path

RENEW = "                                    inner.opened_at = Some(Instant::now());\n"
VERDICT = (
    "                                if let Some(reason) =\n"
    "                                    evidence_verdict(inner.report.as_ref(), &sample)\n"
    "                                {\n"
    "                                    inner.close(&reason);\n"
)


def fail(msg: str) -> None:
    raise RuntimeError(msg)


def mutation_delete_renewal(text: str) -> str:
    pos = text.find(VERDICT)
    if pos < 0:
        fail("verdict block not found")
    ren = text.find(RENEW, pos)
    if ren < 0:
        fail("renewal line not found")
    return text[:ren] + text[ren + len(RENEW) :]


def mutation_errors_renew(text: str) -> str:
    needle = "                            Err(_) => {\n                                *inner\n"
    repl = "                            Err(_) => {\n" + RENEW + "                                *inner\n"
    if text.count(needle) != 1:
        fail(f"Err branch needle count={text.count(needle)}")
    return text.replace(needle, repl)


def mutation_conviction_renews(text: str) -> str:
    needle = "                                    inner.close(&reason);\n"
    pos = text.find(VERDICT)
    if pos < 0:
        fail("verdict block not found")
    close = text.find(needle, pos)
    if close < 0:
        fail("close line not found")
    return text[: close + len(needle)] + RENEW + text[close + len(needle) :]


def mutation_no_baseline_gate(text: str) -> str:
    needle = "if evidence_ticks >= 60 && !ev.in_flight && has_baseline {"
    repl = "if evidence_ticks >= 60 && !ev.in_flight {"
    if text.count(needle) != 1:
        fail(f"baseline gate needle count={text.count(needle)}")
    return text.replace(needle, repl)


def mutation_renewal_before_verdict(text: str) -> str:
    pos = text.find(VERDICT)
    if pos < 0:
        fail("verdict block not found")
    ren = text.find(RENEW, pos)
    if ren < 0:
        fail("renewal line not found")
    without = text[:ren] + text[ren + len(RENEW) :]
    pos2 = without.find(VERDICT)
    if pos2 < 0:
        fail("verdict block not found after removal")
    return without[:pos2] + RENEW + without[pos2:]


MUTATIONS = [
    ("m1-delete-renewal", mutation_delete_renewal),
    ("m2-errors-renew", mutation_errors_renew),
    ("m3-conviction-renews", mutation_conviction_renews),
    ("m4-remove-baseline-gate", mutation_no_baseline_gate),
    ("m5-renewal-before-verdict", mutation_renewal_before_verdict),
]


def failed_tests(output: str) -> list[str]:
    names = sorted(set(re.findall(r"^test (gate::tests::[A-Za-z0-9_]+) \.\.\. FAILED$", output, re.M)))
    if names:
        return names
    # compile errors and source-pin panics can prevent the per-test FAILED lines
    # from being useful; capture explicit panic/test failure headings as evidence.
    return []


def main() -> int:
    if len(sys.argv) < 2:
        print("usage: run.py /tmp/creance-copy [results-dir]", file=sys.stderr)
        return 2
    copy = Path(sys.argv[1]).resolve()
    core = copy / "crates/creance-gate/src/gate/core.rs"
    if not core.exists():
        print(f"missing {core}", file=sys.stderr)
        return 2
    results = Path(sys.argv[2]).resolve() if len(sys.argv) > 2 else Path(__file__).parent / "results"
    results.mkdir(parents=True, exist_ok=True)
    original = core.read_text()

    summary_lines = []
    for name, mutate in MUTATIONS:
        try:
            core.write_text(mutate(original))
        except RuntimeError as e:
            summary_lines.append(f"{name}: MUTATION-ERROR {e}")
            continue
        proc = subprocess.run(
            ["cargo", "test", "-p", "creance-gate"],
            cwd=copy,
            text=True,
            stdout=subprocess.PIPE,
            stderr=subprocess.STDOUT,
            timeout=180,
        )
        core.write_text(original)
        log = results / f"{name}.log"
        log.write_text(proc.stdout)
        fails = failed_tests(proc.stdout)
        status = "RED" if proc.returncode else "GREEN"
        detail = ",".join(fails) if fails else "no-per-test-failure-lines"
        summary_lines.append(f"{name}: {status} rc={proc.returncode} failed=[{detail}] log={log}")

    core.write_text(original)
    summary = results / "SUMMARY.txt"
    summary.write_text("\n".join(summary_lines) + "\n")
    print("\n".join(summary_lines))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
