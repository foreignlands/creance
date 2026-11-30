# SUMMARY — 2026-11-30 round-3 night re-audit (pinned `316dd98`; process gates checked at `aed30ca`)

Audit target: main repo `/Users/shenyiyu/Documents/devin/creance` commit **`316dd98`**
(`fix(security): loopback Host allowlist, noVNC WS subprotocol, per-port token`) —
the round-2 fix commit for F-132/F-133/F-134. The fix commit was **not trusted**:
the binary was rebuilt from `git archive 316dd98` and every claim was reproduced at
runtime. Main HEAD moved to **`aed30ca`** (local commit, **not pushed**:
`origin/main=316dd98`, main ahead by 1) during the audit; it changes only UI/CI files
(`git diff --stat 316dd98..aed30ca` = `scripts/ci.sh`, `ui/package*.json`,
`ui/tsconfig.json`, `ui/src/vendor/novnc.d.ts`, `ui/src/design-mock/shell.tsx`;
`crates/` and `app/` diff empty), so the security verification below applies to
`aed30ca` unchanged. F-139 was re-checked at `aed30ca` (working tree clean).

All runtime work used scratch profiles under `/tmp`, a `git archive` copy and
`CREANCE_CONFIG`; no Lima VM, no `~/.creance`, no launchd, no owner serve, no product
file write. Tooling + raw evidence: `harness/tools/r20-security-fixes/`
(`run_all.sh`, 43+15+9 runtime checks, fake RFB peer, headless Chrome over CDP).
Round-2 tooling/evidence is `harness/tools/r19-security-layers/` and remains the
pre-fix baseline.

## Release-gate verdict

**CONDITIONAL YES — internal J1 / host control plane only. NO for product trial /
external agents.**

Adding setup/up/stop and proceeding to D5 is now acceptable **for the internal J1
scope**: the round-2 S1 blocker (F-132, DNS-rebinding read + mutate + guest shell) is
closed at the HTTP and WS layers, the desktop viewer handshake (F-133) works in a real
browser, and per-port serve tokens (F-134) no longer clobber the running serve. The
conditions are small and none is a security blocker:

1. Fix **F-140** (token-file contract): `serve-token-<port>` has no consumer; docs/tests
   still point at the frozen legacy `serve-token`, so CLI/scripts get 403 after every
   restart. One small patch (serve prints/keeps its own token path, docs/tests updated).
2. **Push `aed30ca`** (F-139): the fixed UI/CI gates are committed locally but
   `origin/main` is still `316dd98`.
3. Keep the desktop claim as **"path verified, guest not verified"**: F-137 (real
   Xvnc/RFB end-to-end) is still unverified; F-133 only proves the WS/viewer path.

Product trial / real external agents remain **NO**: lease rework **F-124/125/127 is
byte-for-byte unchanged** (`git diff --stat 5d9b129..aed30ca -- crates/creance-gate/`
is empty; the round-2 mutation matrix still applies), real desktop e2e unverified
(F-137), external signing/account not re-audited, and F-135/136/138 residuals stand.

## Round-2 blockers / fixes — re-tested (pinned `316dd98`)

| # | Sev | Status | Evidence |
|---|---|---|---|
| **F-132** | S1→resolved | **FIXED.** Rebinding is refused at every layer. GET `/`, `/desktop.html`, `/next.html`, `/api/status`, static JS with `Host: rebind.evil:5193` → **403, no token**; POST `/api/proxy/import-paste` with attacker Host+Origin **and the stolen token** → **403 `{"error":"loopback Host required"}`, store `nodes 0→0`**; POST rebind Host/no Origin → 403; suffix lookalike/`0.0.0.0`/`[::ffff:127.0.0.1]` Hosts → 403. Legitimate shapes pass to business logic (404): loopback Host + Origin same port, **different loopback port**, `localhost`, `[::1]`; remote/`null`/`file:`/suffix Origin → 403; wrong token → 403; HTTP/1.0 no-Host POST → 403. WS `/api/term` and `/api/desktop-ws`: rebind Host+Origin / rebind Host only / remote Origin / null Origin / wrong token → **no 101**; loopback Host+Origin (same or different loopback port) → **101**. Code: `serve.rs:129-141` (Host gate on all requests), `:161-171` (POST token+Host+Origin), `:192-200`/`:221-229` (WS), `:414-434` `host_is_loopback`, `:436-454` `origin_is_loopback`. Round-2 tool re-run: its 4 pre-fix assertions now FAIL exactly at the refusal points (`evidence-f132-r19-oldtest-reversed.txt`, 5/9). |
| **F-133** | S3→resolved (path) | **FIXED.** `desktop.rs:22-24` 101 response no longer carries `Sec-WebSocket-Protocol`. Raw WS against a serve with fake `limactl`/`ssh` shims: 101 **without** the header, binary RFB greeting frame, full RFB 3.8 handshake (`[1,1]`→SecurityResult OK→ServerInit) through the real Rust bridge, `ssh -W 127.0.0.1:5900`, child reaped — 15/15 (`evidence-f133-ws.txt`). **Real headless Chrome 158.0.8127.37 over CDP** loading the host-served `/desktop.html`: WebSocket `open=true`, requested protocols `[]`, selected protocol `""`, no error, noVNC status **已连接** (full RFB handshake), Chrome stderr free of handshake errors — 9/9 (`evidence-f133-browser.json`). Round-2 netlog tool re-run: `no WebSocket handshake error found` (`evidence-f133-netlog-rerun.txt`). What is faked: the Lima instance list and the RFB server only; browser, token injection, WS stack and Rust bridge are real. **F-137 (real guest Xvnc/RFB e2e) remains unverified.** |
| **F-134** | S4→resolved (spec) | **FIXED per spec.** Two serves on one fresh profile: `serve-token-<port1>`/`serve-token-<port2>` are distinct, first serve's file untouched by the second, legacy `serve-token` not clobbered, cross-serve tokens → 403; restart rotates the per-port file. `serve.rs:91-98`. Residual → **F-140**. `evidence-f134-tokens.txt` (all checks PASS + 3 RESIDUAL lines). |
| HTML `no-store` | F-138 part | **FIXED.** `serve.rs:849`; GET `/`, `/desktop.html`, `/next.html` now send `Cache-Control: no-store` + CSP + nosniff + referrer (`evidence-f138-headers.txt`). |

## Residuals re-checked (not re-opened)

| Item | Status |
|---|---|
| **F-135** token hygiene | **Unchanged.** Compare still not constant-time (`serve.rs:165,192,221`), one token shared by POST/term/desktop, no test pins 0600. No new exposure. |
| **F-136** pre-auth work | **Unchanged.** Body up to 1 MiB is read before the token check (`serve.rs:142-148` vs `:161-166`); 64 half-open pre-auth connections still exhaust the 64 slots. Local self-DoS only. |
| **F-137** real Xvnc e2e | **Unverified / unchanged.** No guest built. The browser test now proves the viewer can connect *when* the RFB peer exists; it cannot prove a real guest runs Xvnc. |
| **F-138** headers/CSP | **Partial.** No-store fixed. Still: `unsafe-inline` required by the legacy inline UI, `next.html` served 200, `/index.html?x=1` 404, `HEAD /` 404. Tauri CSP is still a **no-op**: window is `WebviewUrl::External` (`app/src/main.rs:98`), `app.windows=[]` (`app/tauri.conf.json:10`), and Tauri 2.12.7 only injects CSP into asset responses (`tauri-2.12.7/src/manager/mod.rs` `get_asset`), so serve's headers are the only real policy. `app/` unchanged this round. |
| **F-139** process gates | **FIXED at local `aed30ca`** (not pushed). `tsc --noEmit` rc=0 (was 9 errors); UI tests 15/15; `check-ui-dist.sh` wired into `ci.sh:44` and green (rebuild byte-identical, 0 dirty dist paths); UI gates now **fail closed** — node missing rc=1, `ui/node_modules` missing rc=1, healthy rc=0, while the old `316dd98` block prints "ui tests skipped" and returns rc=0. Full `scripts/ci.sh` was not run end-to-end (cargo clippy/doc/release/MSRV/semver not re-run); on pinned `316dd98`: `cargo fmt --check` rc=0, serve unit tests 8/8, `workbench` integration 1/1, `creance-gate` 24/24. `evidence-f139-aed30ca.txt`, `evidence-cargo-pinned-tree.txt`. |
| **F-124/125/127** lease | **Unchanged/blocker for external agents.** `crates/creance-gate/` diff since `5d9b129` is empty; green 24/24 tests are the F-127 point (they miss the mutations). Previous mutation matrix still applies; full re-run deliberately skipped per brief. |
| **F-130 / single instance / quit / tray** | **Unchanged.** `app/` not touched this round; empty capabilities + external window + no cleanup on tray quit stand. |
| **F-123/F-126/F-128/F-129/F-131** | Round-2 statuses stand; F-126's rebinding residual is now closed by F-132. |

## New findings (round 3)

| # | Sev | One line | Repro |
|---|---|---|---|
| **140** | S5 | **Token-file contract is split-brained.** `serve.rs:91-98` writes `serve-token-<port>` each serve and legacy `serve-token` only if absent; **no code reads the per-port file** (`git grep serve-token`), only the integration test (`tests/workbench.rs:61-73`) and docs read legacy. After the first-ever serve the legacy file is frozen: every restart's real token lives only in the per-port file, so consumers following the docs get **403**; stale token files (0600) accumulate one per port forever (verified to persist after exit). Also a startup race: two serves on a *fresh* profile can both see legacy absent (TOCTOU). | `harness/tools/r20-security-fixes/test_f134_tokens.sh` (RESIDUAL lines); `serve.rs:91-98`; `tests/workbench.rs:61-73` |
| **141** | S5 | **Docs still describe the retired defense.** `docs/HANDOFF-2026-11-30-product-review.md:87` says "Origin 和 Host 必须一致" and `harness/attack-surfaces.md:57` says the second gate is "Origin/Host 一致性…同源同端口" — both are now wrong (Host and Origin must *each* be a loopback name; ports may differ) and both still name `<profile>/serve-token`. Misleads operators and future audits. | those two lines vs `serve.rs:153-155` |

## Limitations (not findings)

- `GET /` **without any Host** (raw HTTP/1.0) and with an **empty Host** still returns the
  token-bearing page; browsers always send a Host, and the Tauri status probe needs
  HTTP/1.0 with no Host (`app/src/main.rs:27-33`), so this is the documented compatibility
  branch (`serve.rs:132-141`), not a web-reachable bypass.
- A non-loopback-name Host is now always 403: reaching the workbench via the machine
  hostname / `*.local` / trailing-dot FQDN will fail; loopback names only (also true for
  the Tauri app, which loads `http://127.0.0.1:{port}`, `app/src/main.rs:97`). Intentional;
  document in release notes.
- Pre-existing single-user assumption: the listener is loopback TCP without a peer-uid
  check, so any **other local OS user** could request the token-bearing page. Not changed
  by this fix and not tested with a second user; the 0600 token file is only one of the
  token channels. Out of scope for a single-user Mac but should be stated.
- Post-handshake 1006 when no guest is running is expected (bridge 101 then closes);
  noVNC shows the "桌面未在运行" status. Cosmetic.

## What I could not verify (and the exact next test)

1. **F-137 real Xvnc/RFB end-to-end.** Next: fresh scratch profile → `creance setup` →
   `up` → read `/var/log/creance-toolchain.log` (`vnc=`/`command -v Xvnc`), start the
   oauth/X stack, then `ssh -W 127.0.0.1:5900` and assert the first 12 bytes are
   `RFB 003.008\n`; load `/desktop.html` in a real browser and confirm "已连接" against
   the *real* framebuffer. The round-3 browser harness is ready for that: replace the
   fake `ssh` shim with the real `ssh -W` to the guest and keep the CDP assertions.
2. **Browser-side DNS-rebinding mitigations** (Private/Local Network Access) were not
   modelled; the Host/Origin probes are the HTTP-level equivalent of a rebound page.
3. **Full `scripts/ci.sh`** (clippy/doc/release/MSRV/semver) at `aed30ca`; only the
   F-139-specific gates + the pinned-tree fmt/tests were run.
4. **Tauri runtime** (F-130/F-138): no GUI run, source/config only; capabilities/quit/tray
   behaviour remains as analysed in round 2.

## Cleanup

All servers were scratch-profile processes killed by the traps (no listeners remain on
5193–5196/9333); `/tmp` source copies, the fake-peer shims and the copied `ui/node_modules`
were removed after the run. The only artifacts are the evidence files in
`harness/tools/r20-security-fixes/evidence/` (plus `/tmp/creance-r3*` build copies that
were removed at the end). `~/.creance`, owner Lima instances and launchd services were
not written. The product worktree was clean (0 modified paths) at the time of the F-139
capture; this audit wrote nothing there — unrelated UI edits by a concurrent agent
appeared in the product worktree after the capture and were left untouched.
