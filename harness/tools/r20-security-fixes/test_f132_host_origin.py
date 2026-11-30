#!/usr/bin/env python3
"""R20 round-3: F-132 fixed-behavior probe for the loopback Host/Origin gate.

Derived from the round-2 tool `r19-security-layers/test_dns_rebind.py` (which
asserted the *broken* behavior at ecea357). This version asserts the fixed
behavior at 316dd98: the same DNS-rebinding request that used to read the
token-bearing page and mutate the store must now be refused, while real
loopback/forwarded browser shapes and CLI shapes must still pass the gate.

argv: PORT [OTHER_LOOPBACK_PORT]
OTHER_LOOPBACK_PORT models an ssh -L / preview-proxy front end: loopback name,
different port. It does not need to be listening.
"""
import http.client
import json
import re
import socket
import sys

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 5193
OTHER = int(sys.argv[2]) if len(sys.argv) > 2 else PORT + 7
ATTACK = "rebind.evil"
RESULTS = []


def check(name, cond, detail):
    RESULTS.append(bool(cond))
    print(("PASS " if cond else "FAIL ") + name + " :: " + detail)


def req(method, path, host, headers=None, body=None, origin=None, timeout=5):
    """Request with an explicit Host header (host=None => no Host header at all)."""
    c = http.client.HTTPConnection("127.0.0.1", PORT, timeout=timeout)
    h = {}
    if origin is not None:
        h["Origin"] = origin
    if body is not None:
        h["Content-Length"] = str(len(body))
    if headers:
        h.update(headers)
    c.putrequest(method, path, skip_host=True, skip_accept_encoding=True)
    if host is not None:
        c.putheader("Host", host)
    for k, v in h.items():
        c.putheader(k, v)
    c.endheaders(body)
    r = c.getresponse()
    data = r.read()
    hdrs = dict(r.getheaders())
    c.close()
    return r.status, hdrs, data


def status_of(raw):
    return raw.split(b"\r\n", 1)[0].decode(errors="replace")


def raw_http1(method, path, headers, body=b"", timeout=5):
    """Raw socket request: lets us omit Host (HTTP/1.0 row) or send it empty."""
    req_line = "%s %s HTTP/1.1\r\n" % (method, path)
    payload = req_line.encode() + b"".join(
        ("%s: %s\r\n" % (k, v)).encode() for k, v in headers.items()
    ) + b"\r\n" + body
    s = socket.create_connection(("127.0.0.1", PORT), timeout=timeout)
    s.sendall(payload)
    out = b""
    while True:
        d = s.recv(65536)
        if not d:
            break
        out += d
    s.close()
    return out


def http1_10(method, path):
    s = socket.create_connection(("127.0.0.1", PORT), timeout=5)
    s.sendall(("%s %s HTTP/1.0\r\n\r\n" % (method, path)).encode())
    out = b""
    while True:
        d = s.recv(65536)
        if not d:
            break
        out += d
    s.close()
    return out


def ws_handshake(path, host, origin, token_in_query=True, timeout=5):
    import base64
    import os

    key = base64.b64encode(os.urandom(16)).decode()
    lines = [
        "GET %s HTTP/1.1" % path,
        "Host: %s" % host,
        "Upgrade: websocket",
        "Connection: Upgrade",
        "Sec-WebSocket-Key: %s" % key,
        "Sec-WebSocket-Version: 13",
    ]
    if origin is not None:
        lines.append("Origin: %s" % origin)
    req = "\r\n".join(lines) + "\r\n\r\n"
    s = socket.create_connection(("127.0.0.1", PORT), timeout=timeout)
    s.sendall(req.encode())
    data = b""
    try:
        while True:
            d = s.recv(65536)
            if not d:
                break
            data += d
            if b"\r\n\r\n" in data:
                break
    except socket.timeout:
        pass
    s.close()
    return data


# --------------------------------------------------------------------------
# 1. Read side: the token is injected into HTML, so HTML must be Host-gated.
# --------------------------------------------------------------------------
st, hd, body = req("GET", "/", "127.0.0.1:%d" % PORT)
m = re.search(rb'<meta name="creance-token" content="([0-9a-f]+)">', body)
token = m.group(1).decode() if m else ""
check("loopback GET / -> 200 + token meta",
      st == 200 and len(token) == 48, "status=%s token_len=%d" % (st, len(token)))
check("loopback GET / -> Cache-Control: no-store (F-138 partial fix)",
      hd.get("Cache-Control", "") == "no-store", "Cache-Control=%r" % hd.get("Cache-Control"))

for path in ["/", "/desktop.html", "/next.html"]:
    st, hd, body = req("GET", path, "%s:%d" % (ATTACK, PORT),
                       origin="http://%s:%d" % (ATTACK, PORT))
    leaked = b"creance-token" in body
    check("rebound GET %s -> 403, no token" % path,
          st == 403 and not leaked, "status=%s token_in_body=%s" % (st, leaked))

st, hd, body = req("GET", "/api/status", "%s:%d" % (ATTACK, PORT))
check("rebound GET /api/status -> 403 (control plane unreadable after rebind)",
      st == 403, "status=%s" % st)

st, hd, body = req("GET", "/", "127.0.0.1:%d" % PORT)
asset = re.search(rb'src="(/assets/[^"]+\.js)"', body)
if asset:
    st, hd, body = req("GET", asset.group(1).decode(), "%s:%d" % (ATTACK, PORT))
    check("rebound GET static JS %s -> 403" % asset.group(1).decode(),
          st == 403, "status=%s" % st)

# HTTP/1.0 with no Host at all: the Tauri status probe / CLI form. A browser
# always sends Host, so this is compatibility, not a rebinding hole.
raw = http1_10("GET", "/api/status")
check("HTTP/1.0 no-Host GET /api/status -> 200 (documented CLI compatibility)",
      status_of(raw).startswith("HTTP/1.1 200"), status_of(raw))

# Known limitation, browser-unreachable: an *empty* Host header is treated as
# "no Host" by the gate. Browsers cannot emit an empty Host. Recorded, not PASS.
raw = raw_http1("GET", "/", {"Host": ""})
note_empty = b"creance-token" in raw
print("NOTE empty Host: GET / -> %s token=%s (browser cannot send an empty Host; not a web path)"
      % (status_of(raw), note_empty))

# --------------------------------------------------------------------------
# 2. Mutation side: token alone is not enough — Host and Origin must be loopback.
# --------------------------------------------------------------------------
st, _, body = req("GET", "/api/status", "127.0.0.1:%d" % PORT)
nodes_before = json.loads(body).get("nodes")
yaml = ("proxies:\n  - name: R20-REBIND\n    type: ss\n    server: 192.0.2.10\n"
        "    port: 8388\n    cipher: aes-128-gcm\n    password: x\n")
payload = json.dumps({"name": "rebind-r20", "content": yaml}).encode()
mut = {"Content-Type": "text/plain", "x-creance-token": token}

# The attack that used to be a 200 at ecea357.
st, hd, body = req("POST", "/api/proxy/import-paste", "%s:%d" % (ATTACK, PORT),
                   headers=mut, origin="http://%s:%d" % (ATTACK, PORT), body=payload)
check("REBIND POST import-paste (Host+Origin attacker, stolen token) -> 403",
      st == 403, "status=%s body=%r" % (st, body[:120]))
st, _, body = req("GET", "/api/status", "127.0.0.1:%d" % PORT)
nodes_after = json.loads(body).get("nodes")
check("store unchanged after rebound mutation attempt",
      nodes_before == nodes_after, "nodes %r -> %r" % (nodes_before, nodes_after))

st, hd, body = req("POST", "/api/proxy/import-paste", "%s:%d" % (ATTACK, PORT),
                   headers=mut, body=payload)
check("REBIND POST with NO Origin -> 403 (Host gate alone refuses)",
      st == 403, "status=%s" % st)

for host in ["%s:%d" % (ATTACK, PORT), "127.0.0.1.evil.com:%d" % PORT,
             "localhost.evil.com:%d" % PORT, "0.0.0.0:%d" % PORT,
             "[::ffff:127.0.0.1]:%d" % PORT]:
    st, _, _ = req("POST", "/api/agents/detect", host,
                   headers={"x-creance-token": token}, body=b"{}")
    check("POST non-loopback Host %s -> 403" % host, st == 403, "status=%s" % st)

# Legitimate browser shapes: loopback Host + loopback Origin, ports may differ
# (ssh -L / preview proxy); localhost and [::1] names are accepted too.
for host, origin in [
    ("127.0.0.1:%d" % PORT, "http://127.0.0.1:%d" % PORT),
    ("127.0.0.1:%d" % PORT, "http://127.0.0.1:%d" % OTHER),
    ("localhost:%d" % PORT, "http://localhost:%d" % OTHER),
    ("[::1]:%d" % PORT, "http://[::1]:%d" % PORT),
]:
    st, _, body = req("POST", "/api/agents/detect", host,
                      headers={"x-creance-token": token}, origin=origin, body=b"{}")
    check("POST loopback shape Host=%s Origin=%s passes gate (business 404)" % (host, origin),
          st == 404, "status=%s body=%r" % (st, body[:80]))

st, _, body = req("POST", "/api/agents/detect", "127.0.0.1:%d" % PORT,
                  headers={"x-creance-token": token}, body=b"{}")
check("POST loopback Host + no Origin + token passes gate (CLI shape)",
      st == 404, "status=%s" % st)

for origin in ["http://evil.example", "null", "file://",
               "http://127.0.0.1.evil.example:%d" % PORT]:
    st, _, _ = req("POST", "/api/agents/detect", "127.0.0.1:%d" % PORT,
                   headers={"x-creance-token": token}, origin=origin, body=b"{}")
    check("POST loopback Host + Origin %s -> 403" % origin, st == 403, "status=%s" % st)

st, _, _ = req("POST", "/api/agents/detect", "127.0.0.1:%d" % PORT,
               headers={"x-creance-token": "0" * 48},
               origin="http://127.0.0.1:%d" % PORT, body=b"{}")
check("POST loopback shape + wrong token -> 403 (token stays primary gate)",
      st == 403, "status=%s" % st)

raw = raw_http1("POST", "/api/agents/detect",
                {"x-creance-token": token, "Content-Length": "2"}, b"{}")
check("POST with no Host at all -> 403 (mutations require loopback Host)",
      status_of(raw).startswith("HTTP/1.1 403"), status_of(raw))

# A legitimate mutation must still land: proves the gate is not just blanket-403.
st, hd, body = req("POST", "/api/proxy/import-paste", "127.0.0.1:%d" % PORT,
                   headers=mut, origin="http://127.0.0.1:%d" % PORT, body=payload)
ok = st == 200 and b'"ok":true' in body
st2, _, body2 = req("GET", "/api/status", "127.0.0.1:%d" % PORT)
nodes_final = json.loads(body2).get("nodes")
check("legitimate loopback mutation still works (200, nodes +1)",
      ok and nodes_final == nodes_before + 1,
      "status=%s nodes %r -> %r" % (st, nodes_before, nodes_final))

# --------------------------------------------------------------------------
# 3. WebSocket channels: same gate, query token, loopback Host+Origin required.
# --------------------------------------------------------------------------
st, _, body = req("GET", "/api/agents", "127.0.0.1:%d" % PORT)
agent = json.loads(body)[0]["id"]
term_path = "/api/term?agent=%s&token=%s" % (agent, token)
desk_path = "/api/desktop-ws?token=%s" % token

r = ws_handshake(term_path, "127.0.0.1:%d" % PORT, "http://127.0.0.1:%d" % PORT)
check("term WS loopback Host+Origin+token -> 101",
      r.startswith(b"HTTP/1.1 101"), status_of(r))
check("term WS 101 selects NO subprotocol (correct RFC6455 behavior)",
      b"sec-websocket-protocol" not in r.lower(), "no subprotocol header")

r = ws_handshake(term_path, "127.0.0.1:%d" % PORT, "http://127.0.0.1:%d" % OTHER)
check("term WS loopback + OTHER loopback port Origin -> 101 (ssh -L shape)",
      r.startswith(b"HTTP/1.1 101"), status_of(r))

for label, path, host, origin in [
    ("term rebind Host+Origin", term_path, "%s:%d" % (ATTACK, PORT),
     "http://%s:%d" % (ATTACK, PORT)),
    ("term rebind Host only", term_path, "%s:%d" % (ATTACK, PORT), None),
    ("term remote Origin", term_path, "127.0.0.1:%d" % PORT, "http://evil.example"),
    ("term null Origin", term_path, "127.0.0.1:%d" % PORT, "null"),
    ("term wrong token", "/api/term?agent=%s&token=%s" % (agent, "0" * 48),
     "127.0.0.1:%d" % PORT, "http://127.0.0.1:%d" % PORT),
    ("desktop rebind Host+Origin", desk_path, "%s:%d" % (ATTACK, PORT),
     "http://%s:%d" % (ATTACK, PORT)),
    ("desktop rebind Host only", desk_path, "%s:%d" % (ATTACK, PORT), None),
    ("desktop remote Origin", desk_path, "127.0.0.1:%d" % PORT, "http://evil.example"),
    ("desktop null Origin", desk_path, "127.0.0.1:%d" % PORT, "null"),
    ("desktop wrong token", "/api/desktop-ws?token=%s" % ("0" * 48),
     "127.0.0.1:%d" % PORT, "http://127.0.0.1:%d" % PORT),
]:
    r = ws_handshake(path, host, origin)
    check("%s -> no 101" % label, not r.startswith(b"HTTP/1.1 101"),
          status_of(r) if r else "<connection closed with no response>")

r = ws_handshake(desk_path, "127.0.0.1:%d" % PORT, "http://127.0.0.1:%d" % PORT)
check("desktop WS loopback Host+Origin+token -> 101", r.startswith(b"HTTP/1.1 101"),
      status_of(r))
check("desktop WS 101 selects NO subprotocol (F-133 fix on the bridge handshake)",
      b"sec-websocket-protocol" not in r.lower(), "no subprotocol header")
r = ws_handshake(desk_path, "127.0.0.1:%d" % PORT, "http://127.0.0.1:%d" % OTHER)
check("desktop WS loopback + OTHER loopback port Origin -> 101 (ssh -L shape)",
      r.startswith(b"HTTP/1.1 101"), status_of(r))

# --------------------------------------------------------------------------
print("\nSUMMARY: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
