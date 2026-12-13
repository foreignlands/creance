# SUMMARY — 2026-11-30 round-2 night audit (pinned `ecea357`)

Audit target: main repo HEAD `ecea357` (main advanced to `b35217a` — docs only — during the audit; layer code unchanged) (layers `9f6d8ba` token gate, `7f1569f`
desktop bridge, `ecea357` headers/CSP). Previous audit pin was `5d9b129`;
findings 123–131 were re-read and re-tested against the new commits, not
trusted. All runtime work used scratch profiles under `/tmp` and a
`git archive` copy; no Lima VM, no `~/.creance`, no launchd, no owner instance
was touched. Tooling + raw evidence: `harness/tools/r19-security-layers/`
and `harness/tools/r19-process-gates/`.

## Release-gate verdict

**NO — do not go to D5 and do not add setup/up/stop.** Layer 1's second gate
regressed from "Origin must be loopback" to "Origin == Host", and Host is never
validated: a DNS-rebound page is same-origin with `serve`, reads the token from
`<meta>` and POSTs every mutation route (proven over HTTP on the default port
5173; also reaches a guest `bash` via `/api/term?agent=terminal` and passwordless
RFB via `/api/desktop-ws`). Adding setup/up/stop would put environment
destroy/recreate behind that drive-by path. Fix Host allowlist + the desktop
handshake (F-133) first; layers 2–3 otherwise need only their listed residuals.

## Per-layer status

| Layer | Status | Evidence |
|---|---|---|
| 1 token gate | **REGRESSION (blocker) / partially FIXED** | FIXED: token is generated per serve, injected only into HTML (`serve.rs:80-84`), file is 0600 in a 0700 profile (verified `mode=600`/`700`), token absent from JS/CSS/JSON/stdout/stderr, POST without/wrong token 403 even with no Origin, WS term/desktop token in query is checked and gives no 101 when wrong. REGRESSION: same request is 403 on the `5d9b129` binary but 200 on `ecea357` when Host=Origin=attacker name — DNS rebinding (F-132, `evidence-dns-rebind.txt`, `evidence-regression-old.txt`). Also: compare is not constant-time, a second serve clobbers `serve-token` (F-134), pre-auth body read/64-slot DoS (F-136). |
| 2 desktop bridge | **STILL BROKEN / UNVERIFIED** | Structural fix is real: `desktop.html` is host-served, iframe is same-origin host content, no guest websockify/Python, no `ssh -L`; bridge is `ssh -W 127.0.0.1:5900` (`desktop.rs:35-39`), no host LISTEN port while streaming, WS↔stdio pump works both ways against a fake ssh/RFB peer, child killed on close (`evidence-bridge-fake-ssh.txt`). But the browser viewer cannot connect at all: server sends `Sec-WebSocket-Protocol: binary` without the client offering it; Chrome 158 netlog: `Error during WebSocket handshake: Response must not include 'Sec-WebSocket-Protocol' header if not present in request: binary` (F-133). Real Xvnc end-to-end still unproven: provision keeps `tigervnc… || true` + a permanent toolchain-done marker, and per the main session RFB greeting was never read (F-137). |
| 3 headers/CSP | **PARTIAL — serve FIXED; Tauri STILL BROKEN** | serve HTML now carries CSP (`frame-ancestors 'self'`, `base-uri 'none'`, `form-action 'self'`), `nosniff`, `Referrer-Policy: no-referrer`; JSON/JS carry nosniff+referrer and no CSP; `X-Frame-Options` absent but covered by `frame-ancestors` (live matrix `evidence-headers.txt`). Residual: `unsafe-inline` is required by the legacy inline `onclick`/`style` UI, no `Cache-Control: no-store`, `next.html` still 200, `/index.html?x=1` 404, `HEAD /` 404. The "tightened" Tauri CSP is a no-op for the shipped app: Tauri only injects CSP into `tauri://` asset HTML (`tauri-2.12.7/src/manager/mod.rs:422-445`) while the sole window is `WebviewUrl::External(...)`; `app.windows=[]`, `capabilities.json={}` (F-138, F-130 unchanged). |
| Process gates | **STILL BROKEN** | `scripts/ci.sh` is byte-identical to `5d9b129`: a clean checkout (node present, `ui/node_modules` absent) prints `ui tests skipped` and continues to `echo OK` (`ci.sh:35-39`); `npx tsc --noEmit` is in neither build nor CI and is **red with 9 errors** (incl. new `@novnc/novnc/lib/rfb.js` TS7016 from layer 2); `scripts/check-ui-dist.sh` exists but is never called. UI tests themselves now pass 15/15 (F-129's 11 failures were a `\bwhite\b` regex false positive, fixed by 9f6d8ba). `ui/dist` + `ui_assets.rs` are genuinely fresh (rebuild byte-identical). Cargo side green on the pinned tree: fmt, workbench integration test, 7 serve unit tests, 24 gate tests (F-139, `evidence-process-gates.txt`). |
| Single instance / quit / tray | **STILL BROKEN (unchanged)** | `app/src/main.rs` unchanged since `5d9b129`; no single-instance plugin/lock; close hides window; tray `quit` = `app.exit(0)` with no core/VM/desktop/ssh cleanup; tray start/stop call the library directly (start skips the workbench route's `sync_proxy_revision`); `creance_up`/`creance_stop` would bypass CLI fingerprint/stamp/gate/tunnel preconditions if IPC ever worked, and `capabilities.json={}` keeps them dead. `serve` default port is 5173 (`main.rs:252-255`); token file is per-profile (`paths::join(profile,"serve-token")`). Second-serve token clobber now contradicts the "per-profile token" story (F-134). |
| Lease rework (F-124/125/127) | **STILL BROKEN (unchanged)** | `git diff --stat 5d9b129..ecea357 -- crates/creance-gate/` is empty; `evidence_verdict` still country-only (`gate/mod.rs:267-277`), renewal still resets `opened_at` on any same-country sample, `renew` still takes zero fresh evidence (`core.rs:783-796`), `close()` still does not clear `EvidenceState`/`evidence_ticks` (`mod.rs:175-184`, `core.rs:110-129`). Current gate suite is green (24 tests) — exactly the F-127 point: green tests miss those mutations; the previous mutation matrix still applies. |

## New findings, ranked by severity × reachability

| # | Sev | One line | Repro |
|---|---|---|---|
| 132 | **S2** (S1 once setup/up/stop land) | DNS-rebinding regression: no Host validation + `Origin == Host`; page token read same-origin, then all 13 POST routes + term WS (guest `bash`) + desktop RFB (no VNC password) reachable; old binary 403 | `harness/tools/r19-security-layers/test_dns_rebind.py`, `test_regression_old.sh` |
| 133 | S3 | Desktop viewer 100% cannot connect: server selects unrequested `Sec-WebSocket-Protocol: binary`; Chrome/WebKit must fail | `test_browser_netlog.sh`, `test_ws_gate.py`, `bridge_ws.py` |
| 134 | S4 | Second `serve` on same profile overwrites `serve-token`; running serve keeps old in-memory token → CLI/scripts 403; stale token persists after exit | `test_token_overwrite.sh` |
| 137 | S4 | Layer-2 Xvnc end-to-end unverified: apt still `|| true`, toolchain-done makes a miss permanent, RFB greeting never read; `desktop_open` misreports no-instance as "old provision" | `provision.rs:95-130,389`; `vm.rs:395-430` |
| 138 | S4 | Layer-3 backstop misleading: Tauri CSP cannot act on the external window; serve CSP real but `unsafe-inline`; no cache headers; `next.html`/query/HEAD residuals | `test_headers.sh`, `evidence-layer3-tauri-csp.txt` |
| 135 | S5 | Token hygiene/test gaps: non-constant-time `!=`, lifetime shared by POST+term+desktop, no 0600 assertion (contrary to commit claim), no WS-gate tests | `test_token_hygiene.py`; `serve.rs:147,174,210` |
| 136 | S5 | Pre-auth body read before gate (1 MiB), 64 half-open pre-auth connections exhaust all 64 slots (65th = 503); local self-DoS | `test_token_hygiene.py` |
| 139 | S5 | Process gates: tsc red/unwired, clean-checkout CI skips UI tests and prints OK, dist checker unwired (dist itself fresh) | `harness/tools/r19-process-gates/check.sh` |

Also updated statuses: F-123 FIXED structurally (guest-provided page path gone),
F-126 FIXED by the token gate (residual rebind in F-132), F-128/F-129/F-131
partially fixed, F-130/F-124/F-125/F-127 unchanged, F-133/F-137 cover the
layer-2 gaps.

## What I could not verify, with the exact next test

1. **Real Xvnc/RFB end-to-end (F-137).** No 8 GB VM was built (constraint).
   Next: fresh scratch profile `CREANCE_CONFIG=/tmp/x creance setup` → `up` →
   read `/var/log/creance-toolchain.log` (`vnc=`/`command -v Xvnc`), run
   `creance-oauth start`, then `ssh -W 127.0.0.1:5900` and assert the first 12
   bytes are `RFB 003.008\n`; then load a desktop viewer in a browser. If no new
   VM is allowed, install Xvnc by hand into one existing scratch guest and
   re-run the greeting assertion.
2. **Browser-side mitigation of DNS rebinding (F-132).** The HTTP-level proof is
   complete; whether this Chrome/WebKit build blocks public→local requests
   (Private/Local Network Access) was not measured. Next: serve an attacker
   page from a local public-ish origin and have it resolve a name from a public
   IP to 127.0.0.1 (hosts-file/`--host-resolver-rules`), then click through; or
   test with the actual WKWebView/Tauri build.
3. **Tauri runtime behaviour (F-130/F-138).** Only source + generated ACL were
   audited; no GUI run. Next: `cargo tauri build` (or `cargo run` with a scratch
   `CREANCE_CONFIG`), invoke a command from the external page and observe the
   ACL denial, then quit via tray and check whether core/VM/desktop/ssh remain.
4. **Full `scripts/ci.sh`** (clippy/doc/release/MSRV) was not run end to end;
   only the pinned-tree fmt/tests/UI/typecheck/dist checks were. Next:
   `sh scripts/ci.sh` on the pinned tree in a clean environment with `npm ci`
   applied.
5. **`creance oauth` native-VNC CLI path** (still uses `ssh -L` to guest
   5900) was not run against a real guest; next: same guest as (1), connect a
   native VNC client to the printed `vnc://127.0.0.1:<port>`.

## Cleanup

All servers were scratch-profile processes killed by the harness traps; the
only long-lived artifacts are the evidence files committed here. `/tmp` source
copies and fake-ssh shims were removed after the run. `~/.creance`, owner Lima
instances, launchd services and the main worktree were neither read nor
written except for `git log/diff/archive` read-only commands.
