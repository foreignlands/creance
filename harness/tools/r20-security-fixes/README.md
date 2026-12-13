# R20 — 2026-11-30 round-3 night re-audit: fixed-behavior probes for F-132/133/134

Audit target: main repo `<repo>/creance` commit **`316dd98`**
(`fix(security): loopback Host allowlist, noVNC WS subprotocol, per-port token`),
the round-2 fix commit for findings F-132/F-133/F-134. The round-2 baseline
tooling lives in `../r19-security-layers/` and asserts the *broken* behavior at
`ecea357`; **do not run r19 against this binary** — `test_dns_rebind.py` and
`test_ws_gate.py` there expect the pre-fix 200/101 outcomes.

Everything here is scratch-only and offline: no Lima VM, no `~/.creance`, no
launchd, no owner instance. Servers run with `CREANCE_CONFIG` pointing at a
`mktemp` profile; the bridge test fakes `limactl`/`ssh` (fake RFB 3.8 peer, no
guest/Xvnc) and drives a real headless Chrome over CDP. `/tmp` scratch is
removed by the traps; only `evidence/` is kept.

## Build the pinned binary (outside this repo; writes only /tmp)

```sh
git -C /path/to/creance archive 316dd98 | tar -x -C /tmp/creance-r3
(cd /tmp/creance-r3 && cargo build -p creance)
```

`ui/dist` is committed and embedded at compile time, so the Rust build needs
no node toolchain. `cargo build -p creance` finished in seconds on the round-2
toolchain cache.

## Run

```sh
BIN=/tmp/creance-r3/target/debug/creance sh run_all.sh evidence/
# optional: CHROME="/Applications/Google Chrome.app/Contents/MacOS/Google Chrome"
# ports: serve1 5193, F-134 A 5194, F-134 B 5196, bridge serve 5195, CDP 9333
```

## Files / what each proves

| file | finding | proof |
|---|---|---|
| `test_f132_host_origin.py` | **F-132 FIXED** | Derived from r19's `test_dns_rebind.py`, inverted to assert the fix. Rebound `GET /`, `/desktop.html`, `/next.html`, `/api/status`, static JS → **403, no token**; rebind POST with stolen token+attacker Host/Origin → **403 and store unchanged**; loopback Host + loopback Origin (same port, other loopback port, `localhost`, `[::1]`) still passes to business logic; remote/`null`/`file:`/suffix-lookalike Origins → 403; WS `/api/term` and `/api/desktop-ws`: rebind/remote/null → no 101, loopback → 101. Also records the empty-Host limitation (browser-unreachable). |
| `test_f133_ws.py` | **F-133 FIXED** | Raw WS against a serve started with fake `limactl`/`ssh` shims: 101 carries **no** `Sec-WebSocket-Protocol`; the fake RFB 3.8 greeting arrives as a WS binary frame; the full RFB handshake (version `[1,1]`, SecurityResult OK, ServerInit) completes through the real Rust bridge; `ssh -W 127.0.0.1:5900` invocation shape; child reaped on close. |
| `test_f133_browser.mjs` | **F-133 FIXED (browser-observed)** | Real headless Chrome (158.0.8127.37) over CDP loads the host-served `/desktop.html`, instruments `window.WebSocket` before page scripts, and reports: `open=true`, requested protocols `[]`, selected protocol `""`, no error, noVNC status **已连接** (full RFB handshake), Chrome stderr free of handshake errors. The old 1006 handshake rejection is gone. |
| `test_f134_tokens.sh` (+ `test_token_overwrite.sh` wrapper for the round-2 name) | **F-134 FIXED (spec)** | Two serves on one profile: `serve-token-<port>` per serve, first serve's file untouched by the second, legacy `serve-token` not clobbered, cross-serve tokens get 403; restart rotates the per-port file. **RESIDUAL:** legacy file freezes at the first-ever token and is stale/403 after a restart (F-140). |
| `test_f138_headers.sh` | F-138 partial | HTML/desktop/next now carry `Cache-Control: no-store` plus CSP/nosniff/referrer; token absent from JS/CSS; rebind GET is 403. **RESIDUALS:** `unsafe-inline` still required, `next.html` still 200, query/HEAD still 404. |
| `fake_rfb_peer.py` | support | The fake `ssh -W` RFB 3.8 peer (no guest, no Xvnc). |
| `run_all.sh` | driver | Provenance (binary sha256 + markers), scratch profiles, all of the above. |

## Caveats

- **Real Xvnc/RFB end-to-end (F-137) is still unverified**: the RFB server here
  is a hand-written fake; no Lima guest was built or touched. The browser test
  proves the WS/viewer path, not that a real guest has Xvnc running.
- Browser-side DNS-rebinding mitigations (Private/Local Network Access) were not
  modelled; the Host/Origin tests are the HTTP-level equivalent of a rebound
  browser and were unchanged from r19's methodology.
- `/tmp` scratch is deleted after the run; `evidence/` is the only artifact.
