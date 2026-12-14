#!/usr/bin/python3 -I
"""Summarizes r29 mutation runs: for each variant output file, which tests
failed (red), and whether each intended test name appears among them.
Reds come from both cargo shapes: the `test <name> ... FAILED` progress line
and the `---- <suite>::<name> stdout ----` failures block. Compile errors
count cargo's `error:` lines except the `error: test failed` footer.
Writes one line per variant to stdout."""
import pathlib
import re

HERE = pathlib.Path(__file__).parent
INTENDED = {
    "n1": "a_running_check_is_waited_for_by_rebuilding_starting_and_stopping",
    "n2": "each_lifecycle_request_asks_what_to_wait_for_before_it_begins",
    "n3": "a_check_does_not_begin_while_the_lifecycle_lock_is_held each_lifecycle_request_asks_what_to_wait_for_before_it_begins",
    "n4": "each_lifecycle_request_asks_what_to_wait_for_before_it_begins",
    "n5": "a_running_check_is_waited_for_by_rebuilding_starting_and_stopping",
    "n6": "the_security_checks_report_is_asked_for_with_a_token",
    "n7": "the_security_checks_report_is_asked_for_with_a_token",
    "n8": "a_fault_that_keeps_coming_back_as_slow_is_counted_and_then_said",
    "n9": "a_fault_that_keeps_coming_back_as_slow_is_counted_and_then_said",
    "n10": "a_fault_that_keeps_coming_back_as_slow_is_counted_and_then_said",
    "n11": "a_fault_that_keeps_coming_back_as_slow_is_counted_and_then_said",
    "n12": "a_fault_that_keeps_coming_back_as_slow_is_counted_and_then_said",
}

for out in sorted(HERE.glob("r29-*.out")):
    name = out.stem.replace("r29-", "")
    text = out.read_text(encoding="utf-8", errors="replace")
    compile_errors = len(
        [
            line
            for line in re.findall(r"^error.*", text, re.M)
            if not line.startswith("error: test failed")
        ]
    )
    reds = sorted(
        set(re.findall(r"^test (\S+) \.\.\. FAILED", text, re.M))
        | set(re.findall(r"^---- (\S+) stdout ----", text, re.M))
    )
    results = re.findall(r"test result: (\w+)\. (\d+) passed; (\d+) failed", text)
    passed = sum(int(p) for _, p, _ in results)
    failed = sum(int(f) for _, _, f in results)
    intended = INTENDED.get(name, "")
    wanted = intended.split()
    hit = [t for t in wanted if any(t in r for r in reds)] if wanted else []
    unexpected = [r for r in reds if not any(t in r for t in wanted)] if wanted else []
    print(
        f"{name}: compile-errors={compile_errors} | {passed} passed; {failed} failed | "
        f"red: {' '.join(reds) if reds else 'none'} | "
        f"intended: {intended or '-'} | red-on-intended: {'yes' if hit else ('no' if wanted else '-')} | "
        f"unexpected-red: {' '.join(unexpected) if unexpected else ''}"
    )
