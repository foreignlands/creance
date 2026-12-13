#!/usr/bin/env python3
"""R19: token injection scope, log hygiene, file mode, and pre-auth body
handling (findings F-132/F-135/F-136).

argv: PORT PROFILE_DIR SERVE_LOG
"""
import http.client
import os
import re
import socket
import stat
import sys
import time

PORT = int(sys.argv[1])
PROFILE = sys.argv[2]
LOG = sys.argv[3]
RESULTS = []


def check(name, cond, detail):
    RESULTS.append(cond)
    print(("PASS " if cond else "FAIL ") + name + " :: " + detail)


def req(method, path, headers=None, body=None):
    c = http.client.HTTPConnection("127.0.0.1", PORT, timeout=6)
    h = {"Host": "127.0.0.1:%d" % PORT}
    if body is not None:
        h["Content-Length"] = str(len(body))
    if headers:
        h.update(headers)
    c.request(method, path, body=body, headers=h)
    r = c.getresponse()
    data = r.read()
    c.close()
    return r.status, dict(r.getheaders()), data


st, hd, html = req("GET", "/")
m = re.search(rb'<meta name="creance-token" content="([0-9a-f]+)">', html)
token = m.group(1).decode()
check("token shape 48 hex", len(token) == 48 and re.fullmatch(r"[0-9a-f]{48}", token) is not None,
      "len=%d" % len(token))
check("token NOT in JSON payload", token.encode() not in req("GET", "/api/status")[2], "/api/status")
check("token NOT in main JS asset", token.encode() not in req("GET", "/assets/main-DCR5sVAm.js")[2],
      "main JS (token injected only into HTML)")
check("token NOT in CSS asset", token.encode() not in req("GET", "/assets/main-Bgi9uvWI.css")[2], "main CSS")
for p in ("/next.html", "/desktop.html"):
    st, hd, b = req("GET", p)
    check("token injected into %s" % p, token.encode() in b, "status=%s" % st)

log = open(LOG, "rb").read()
check("token NOT in serve stdout/stderr", token.encode() not in log, "log=%r" % log[:160])

path = os.path.join(PROFILE, "serve-token")
filetok = open(path).read().strip()
mode = stat.S_IMODE(os.stat(path).st_mode)
pmode = stat.S_IMODE(os.stat(PROFILE).st_mode)
check("serve-token content == injected token", filetok == token, "file=%s..." % filetok[:8])
check("serve-token mode is 0600", mode == 0o600, "mode=%o" % mode)
check("profile dir mode is 0700", pmode == 0o700, "mode=%o" % pmode)

# ---- pre-auth body handling (code reads body BEFORE the token gate) ----
s = socket.create_connection(("127.0.0.1", PORT), timeout=5)
s.sendall(b"POST /api/proxy/stop HTTP/1.1\r\nHost: 127.0.0.1:%d\r\n"
          b"Content-Length: 1048577\r\n\r\n" % PORT)
t0 = time.time()
data = s.recv(4096)
dt = time.time() - t0
check("pre-auth oversized body rejected before body read (400 fast)",
      data.startswith(b"HTTP/1.1 400") and dt < 2.0, "%.0fms %r" % (dt * 1000, data[:50]))
s.close()

body = b"x" * (1 << 20)
t0 = time.time()
st, hd, b = req("POST", "/api/proxy/stop", body=body)
dt = time.time() - t0
check("pre-auth 1 MiB body is accepted+read, then 403", st == 403 and dt < 5,
      "status=%s %.0fms" % (st, dt * 1000))

s = socket.create_connection(("127.0.0.1", PORT), timeout=5)
s.sendall(b"POST /api/proxy/stop HTTP/1.1\r\nHost: 127.0.0.1:%d\r\n"
          b"Content-Length: 1048576\r\n\r\n0123456789" % PORT)
time.sleep(1.0)
st, hd, _ = req("GET", "/api/status")
check("partial pre-auth body occupies one worker; other connections still served", st == 200,
      "second conn status=%s" % st)
try:
    s.settimeout(1)
    s.recv(100)
    blocked = False
except socket.timeout:
    blocked = True
check("server blocked reading unauthenticated body (no response within 1s)", blocked, "read timeout")
s.close()

socks = []
try:
    for _ in range(64):
        c = socket.create_connection(("127.0.0.1", PORT), timeout=5)
        c.sendall(b"POST /api/x HTTP/1.1\r\nHost: 127.0.0.1:%d\r\n"
                  b"Content-Length: 1048576\r\n\r\n0" % PORT)
        socks.append(c)
    time.sleep(0.8)
    s = socket.create_connection(("127.0.0.1", PORT), timeout=5)
    s.sendall(b"GET /api/status HTTP/1.1\r\nHost: 127.0.0.1:%d\r\n\r\n" % PORT)
    d = s.recv(4096)
    check("65th pre-auth connection gets 503 Busy (64-slot exhaustion)",
          d.startswith(b"HTTP/1.1 503"), d[:50].decode(errors="replace"))
    s.close()
finally:
    for c in socks:
        try:
            c.close()
        except OSError:
            pass
time.sleep(0.5)
st, hd, _ = req("GET", "/api/status")
check("server recovers after exhaustion", st == 200, "status=%s" % st)

print("\nSUMMARY: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
