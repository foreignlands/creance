# R19 — 2026-11-30 round-2 night audit: security-layer runtime probes

> **Round-3 note (pinned `316dd98`):** this directory is the round-2 baseline and
> asserts the *pre-fix* (broken) behavior at `ecea357`. After `316dd98` the
> DNS-rebinding and desktop-handshake outcomes are inverted; use
> `../r20-security-fixes/` for fixed-behavior verification. Re-running these tools
> against the fixed binary shows FAIL lines at exactly the fixed points (see
> `../r20-security-fixes/evidence/evidence-f132-r19-oldtest-reversed.txt` and
> `evidence-f133-netlog-rerun.txt`).

Audit target: main repo `<repo>/creance` HEAD `ecea357` (layers `9f6d8ba` token
gate, `7f1569f` desktop bridge, `ecea357` headers/CSP). Reproduces the
findings F-132…F-138.

Everything here is scratch-only and offline: no Lima VM, no `~/.creance`, no
launchd, no real network fetch. Servers run with `CREANCE_CONFIG` pointing at
a `mktemp` profile; the bridge test fakes `limactl`/`ssh` so no guest exists.

## Build the pinned binary (outside this repo; writes only /tmp)

```sh
git -C /path/to/creance archive ecea357 | tar -x -C /tmp/creance-r2
(cd /tmp/creance-r2 && cargo build -p creance)
# regression comparison binary (optional):
git -C /path/to/creance archive 5d9b129 | tar -x -C /tmp/creance-old
(cd /tmp/creance-old && cargo build -p creance)
```

`ui/dist` is committed and embedded at compile time, so the Rust build needs
no node toolchain.

## Run

```sh
BIN=/tmp/creance-r2/target/debug/creance \
OLD_BIN=/tmp/creance-old/target/debug/creance \
sh run_all.sh evidence/
```

Default ports: serve1 `5173` (the shipped `creance serve` default —
proves the DNS-rebinding test against the real default), serve2 `5174`, old
`5181`. The script cleans its `/tmp` scratch on exit and only writes into
`evidence/`.

## Files / what each proves

| file | finding | proof |
|---|---|---|
| `test_dns_rebind.py` | **F-132 (S2, regression)** | With `Host: rebind.evil:5173` the loopback server serves `/` including the token `<meta>`; a POST with the same Host, `Origin: http://rebind.evil:5173` and that token mutates the store (200, node count 1). Controls show token, Origin==Host and no-Origin paths separately. |
| `test_ws_gate.py` | F-132 / **F-133 (S2)** | Terminal + desktop-ws token/Origin gating works for same-origin; DNS-rebind Host+Origin also passes. `/api/desktop-ws` answers `Sec-WebSocket-Protocol: binary` although the client offered none → browser rejects before RFB. |
| `test_token_hygiene.py` | F-132 / F-135 / F-136 | Token only in HTML; not in JS/CSS/JSON/log; 0600 file + 0700 profile; pre-auth body is read before the gate (1 MiB), a half body holds a worker, 64 such connections exhaust the 64-slot ceiling (65th = 503). |
| `test_headers.sh` | layer 3 | HTML carries CSP (`frame-ancestors 'self'`, `unsafe-inline`), nosniff, `Referrer-Policy`; JSON/JS carry nosniff+referrer, no CSP; no `X-Frame-Options`; no `Cache-Control`; `next.html` 200, `/index.html?x=1` 404, HEAD `/` 404. |
| `test_browser_netlog.sh` | **F-133** | Headless Chrome loads host-served `desktop.html`, injects the token, then its netlog records `Error during WebSocket handshake: Response must not include 'Sec-WebSocket-Protocol' header if not present in request: binary`. |
| `test_token_overwrite.sh` | **F-134 (S4)** | A second `serve` on the same profile rewrites `<profile>/serve-token`; the first serve keeps its old in-memory token → file token gets 403 from the still-running serve, and the stale file persists after the second serve exits. |
| `test_bridge_ws.sh` + `bridge_ws.py` | layer 2 code path / F-137 | Real Rust bridge pumps WS ↔ `ssh -W` stdio with a fake ssh/RFB peer: greeting arrives as a binary frame, client bytes reach ssh stdin, no extra host LISTEN socket, child killed on close. **Does not** prove a real guest has Xvnc. |
| `test_regression_old.sh` | **F-132 regression** | Same attacker-Origin POST: binary `5d9b129` answers **403** (old loopback-Origin rule), while `ecea357` answers **200** with attacker Host+Origin. Also shows the old loopback-origin hole (200 for `Origin: http://127.0.0.1:6080`). |

## Evidence

`evidence/` holds the captured output of one full run plus the browser netlog
finding and the process-gate checks (`harness/tools/r19-process-gates/`).

## Caveats

- The bridge test's ssh/RFB peer is fake; a real Lima guest + Xvnc + RFB
  greeting is still unverified (F-137, next test documented there).
- The DNS-rebinding test sets Host/Origin headers directly (the HTTP-level
  equivalent of a browser after DNS rebind). Browser-side enforcement of
  Private/Local Network Access was not modelled; on a browser that blocks
  public→local fetches the drive-by path would need review.
