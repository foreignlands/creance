# r21-delta-7cd94f5 — round-4 night audit tooling (2026-12-13)

Scope: 93 commits after round 3, pinned `7cd94f5`. Worktree `../creance-audit`
branch `audit/2026-12-13`.

- `run_mutations.sh` — lease-rework mutation matrix (mu1..mu5/probe/clean) against
  a full crates/ copy in `/tmp/creance-audit-r4/mut/ws`; findings 142/143.
- `probe_epoch_reentry.rs` — appended to the copied gate tests by `run_mutations.sh probe`;
  deterministic demonstration of the evidence-slot epoch re-entry (F-142).
- `live_serve_smoke.sh` — fresh scratch profile serve, 14 checks over the D5
  first-boot gates (Host/Origin/token, events ring, config-reset backup perms,
  stale-token cleanup, WS pre-auth refusal).
- `evidence/` — mutation logs (mut-*.log + mutation-matrix.txt), live smoke
  transcript (live-serve-smoke.txt), F-136 half-open 503 capture
  (f136-halfopen-503.txt), CI baseline log at /tmp (CI_EXIT=0; copy: ci-baseline.txt).

Scratch profiles lived under /tmp/creance-audit-r4/ and were removed after the run.
