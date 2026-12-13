#!/usr/bin/env python3
"""R19: token/Origin gate on /api/term and /api/desktop-ws (raw handshakes).

Also pins the layer-2 browser defect (finding F-133): /api/desktop-ws answers
with `Sec-WebSocket-Protocol: binary` although the client offered no
subprotocol. noVNC 1.6.0 (ui/desktop.ts) calls `new WebSocket(url)` with no
protocols, so a conforming browser MUST fail the handshake."""
import base64
import http.client
import json
import os
import socket
import sys

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 5173
RESULTS = []


def check(name, cond, detail):
    RESULTS.append(cond)
    print(("PASS " if cond else "FAIL ") + name + " :: " + detail)


def page_token():
    c = http.client.HTTPConnection("127.0.0.1", PORT, timeout=5)
    c.request("GET", "/", headers={"Host": "127.0.0.1:%d" % PORT})
    r = c.getresponse()
    body = r.read()
    c.close()
    import re
    m = re.search(rb'<meta name="creance-token" content="([0-9a-f]+)">', body)
    if not m:
        raise SystemExit("no token in /")
    return m.group(1).decode()


def first_agent():
    c = http.client.HTTPConnection("127.0.0.1", PORT, timeout=5)
    c.request("GET", "/api/agents", headers={"Host": "127.0.0.1:%d" % PORT})
    r = c.getresponse()
    body = r.read()
    c.close()
    return json.loads(body)[0]["id"]


def hs(path, host, origin):
    key = base64.b64encode(os.urandom(16)).decode()
    req = ("GET %s HTTP/1.1\r\nHost: %s\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
           "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n" % (path, host, key))
    if origin is not None:
        req += "Origin: %s\r\n" % origin
    req += "\r\n"
    s = socket.create_connection(("127.0.0.1", PORT), timeout=5)
    s.sendall(req.encode())
    try:
        data = s.recv(65536)
    except socket.timeout:
        data = b"<timeout>"
    s.close()
    return data


token = page_token()
agent = first_agent()
origin = "http://127.0.0.1:%d" % PORT

r = hs("/api/term?agent=%s&token=%s" % (agent, token), "127.0.0.1:%d" % PORT, origin)
check("term WS valid token+agent -> 101", r.startswith(b"HTTP/1.1 101"),
      r.split(b"\r\n")[0].decode(errors="replace"))
check("term WS 101 does NOT select a subprotocol (correct)", b"sec-websocket-protocol" not in r.lower(),
      "no subprotocol header")
r = hs("/api/term?agent=%s" % agent, "127.0.0.1:%d" % PORT, origin)
check("term WS no token -> no 101", not r.startswith(b"HTTP/1.1 101"), "resp=%r" % r[:60])
r = hs("/api/term?agent=%s&token=deadbeef" % agent, "127.0.0.1:%d" % PORT, origin)
check("term WS wrong token -> no 101", not r.startswith(b"HTTP/1.1 101"), "resp=%r" % r[:60])
r = hs("/api/term?agent=%s&token=%s" % (agent, token), "127.0.0.1:%d" % PORT, "http://evil.example")
check("term WS valid token + remote Origin -> no 101", not r.startswith(b"HTTP/1.1 101"),
      "resp=%r" % r[:60])
r = hs("/api/term?agent=%s&token=%s" % (agent, token), "rebind.evil:5173", "http://rebind.evil:5173")
check("term WS rebound Host+Origin + token -> 101 (rebind reaches guest shell)", r.startswith(b"HTTP/1.1 101"),
      r.split(b"\r\n")[0].decode(errors="replace"))

r = hs("/api/desktop-ws?token=%s" % token, "127.0.0.1:%d" % PORT, origin)
check("desktop WS valid token -> 101", r.startswith(b"HTTP/1.1 101"), "resp=%r" % r[:120])
check("desktop WS 101 selects 'binary' although client offered none (browser handshake trap)",
      b"sec-websocket-protocol: binary" in r.lower(), "violates RFC6455 when client offers none")
r = hs("/api/desktop-ws?token=0", "127.0.0.1:%d" % PORT, origin)
check("desktop WS wrong token -> no 101", not r.startswith(b"HTTP/1.1 101"), "resp=%r" % r[:60])
r = hs("/api/desktop-ws?token=%s" % token, "rebind.evil:5173", "http://rebind.evil:5173")
check("desktop WS rebound Host+Origin + token -> 101 (rebind reaches guest RFB)", r.startswith(b"HTTP/1.1 101"),
      r.split(b"\r\n")[0].decode(errors="replace"))

print("\nSUMMARY: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
