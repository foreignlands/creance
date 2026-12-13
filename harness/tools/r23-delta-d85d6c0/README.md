# r23 — delta audit of d85d6c0 (night round 6, 2026-12-13)

- `evidence/` — mutation battery (m-*.log, one log per mutant with the exact
  injected patch in the header and full cargo test output), clean baselines,
  the exit-status probe, the curl proxy-precedence check, and the VM trust
  experiments (vm-probe-r6.log).
- `exitprobe/` — path-dep probe showing `guest_script_within` returns Ok for a
  script that exits nonzero (finding 150). `cargo run` from its own directory.
- `mutation-workspace/` — NOT committed; the battery ran in /tmp against a copy.

Clean baselines after revert (workspace copy): creance-gate 63 passed, creance-vm
110 passed, creance 77 passed. The real repository's crates/ was never touched.
