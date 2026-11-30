#!/usr/bin/env python3
"""R20 round-3: F-133 fixed behavior + layer-2 bridge data path (fake peer).

Runs against a `serve` process started with a PATH shim whose `limactl` prints
a running instance and whose `ssh -W` acts as a minimal RFB 3.8 server (see
run_all.sh). What is real: the host-served page token, the Rust WebSocket
handshake, the Rust bridge, the `ssh -W 127.0.0.1:5900` command shape, the
WS<->stdio byte pump and frame codec. What is faked: the Lima instance list and
the Xvnc/RFB server (no guest, no Xvnc — F-137 remains unverified).

Assertions:
  * 101 and NO Sec-WebSocket-Protocol header (round-2 sent `binary` unrequested)
  * binary RFB greeting arrives as a WS binary frame
  * a full RFB 3.8 no-auth handshake completes through the bridge
  * rebind Host/Origin, remote Origin, node/remote token => no upgrade
  * loopback Host + different-loopback-port Origin => upgrade (ssh -L shape)

argv: PORT SSH_LOG
"""
import base64
import json
import os
import re
import socket
import struct
import sys
import time

PORT = int(sys.argv[1]) if len(sys.argv) > 1 else 5195
SSH_LOG = sys.argv[2] if len(sys.argv) > 2 else "/tmp/creance-r20/fake-ssh.log"
ATTACK = "rebind.evil"
OTHER = PORT + 7
RESULTS = []


def check(name, cond, detail):
    RESULTS.append(bool(cond))
    print(("PASS " if cond else "FAIL ") + name + " :: " + detail)


def http_get(path, host):
    s = socket.create_connection(("127.0.0.1", PORT), timeout=5)
    s.sendall(("GET %s HTTP/1.1\r\nHost: %s\r\nConnection: close\r\n\r\n" % (path, host)).encode())
    out = b""
    while True:
        d = s.recv(65536)
        if not d:
            break
        out += d
    s.close()
    return out


def page_token():
    raw = http_get("/", "127.0.0.1:%d" % PORT)
    m = re.search(rb'<meta name="creance-token" content="([0-9a-f]+)">', raw)
    if not m:
        raise SystemExit("FAIL: no token in loopback /")
    return m.group(1).decode()


def handshake(token, host=None, origin=None, timeout=6):
    if host is None:
        host = "127.0.0.1:%d" % PORT
    # origin=None => the normal loopback browser Origin; origin="" => no Origin
    if origin is None:
        origin = "http://127.0.0.1:%d" % PORT
    key = base64.b64encode(os.urandom(16)).decode()
    path = "/api/desktop-ws?token=%s" % token
    lines = [
        "GET %s HTTP/1.1" % path,
        "Host: %s" % host,
        "Upgrade: websocket",
        "Connection: Upgrade",
        "Sec-WebSocket-Key: %s" % key,
        "Sec-WebSocket-Version: 13",
    ]
    if origin:
        lines.insert(2, "Origin: %s" % origin)
    s = socket.create_connection(("127.0.0.1", PORT), timeout=timeout)
    s.sendall(("\r\n".join(lines) + "\r\n\r\n").encode())
    buf = b""
    while b"\r\n\r\n" not in buf:
        try:
            d = s.recv(4096)
        except socket.timeout:
            d = b""
        if not d:
            s.close()
            return None, b"", b""
        buf += d
    head, rest = buf.split(b"\r\n\r\n", 1)
    return s, head + b"\r\n\r\n", rest


def read_frame(s, buf):
    while True:
        if len(buf) >= 2:
            ln = buf[1] & 0x7F
            off = 2
            if ln == 126 and len(buf) >= 4:
                ln = struct.unpack(">H", buf[2:4])[0]
                off = 4
            elif ln == 127 and len(buf) >= 10:
                ln = struct.unpack(">Q", buf[2:10])[0]
                off = 10
            if len(buf) >= off + ln:
                return buf[0] & 0x0F, buf[off:off + ln], buf[off + ln:]
        d = s.recv(65536)
        if not d:
            return None, None, b""
        buf += d


def send_bin(s, payload):
    mask = os.urandom(4)
    if len(payload) < 126:
        hdr = bytes([0x82, 0x80 | len(payload)])
    else:
        hdr = bytes([0x82, 0x80 | 126]) + struct.pack(">H", len(payload))
    s.sendall(hdr + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))


def status_line(head):
    return head.split(b"\r\n", 1)[0].decode(errors="replace") if head else "<no response>"


def ws_head_has_subprotocol(head):
    return b"sec-websocket-protocol" in head.lower()


# --- negative matrix: no upgrade from non-loopback shapes -------------------
for label, host, origin, token in [
    ("rebind Host+Origin + valid token", "%s:%d" % (ATTACK, PORT),
     "http://%s:%d" % (ATTACK, PORT), None),
    ("rebind Host only + valid token", "%s:%d" % (ATTACK, PORT), "", None),
    ("loopback Host + remote Origin", "127.0.0.1:%d" % PORT, "http://evil.example", None),
    ("loopback Host + null Origin", "127.0.0.1:%d" % PORT, "null", None),
    ("loopback shape + wrong token", None, None, "0" * 48),
]:
    tok = token if token is not None else page_token()
    s, head, _ = handshake(tok, host, origin)
    if s is not None:
        s.close()
    check("%s -> no 101" % label, not head.startswith(b"HTTP/1.1 101"), status_line(head))

# --- positive: real browser-shaped loopback handshake + RFB greeting -------
token = page_token()
s, head, rest = handshake(token)
check("desktop WS loopback Host+Origin+token -> 101", head.startswith(b"HTTP/1.1 101"),
      status_line(head))
check("101 carries NO Sec-WebSocket-Protocol (F-133 fixed)", not ws_head_has_subprotocol(head),
      "no subprotocol header (client requested none)")

op, payload, rest = read_frame(s, rest)
check("bridge -> browser binary frame with RFB greeting",
      op == 0x2 and payload == b"RFB 003.008\n", "opcode=%s payload=%r" % (op, payload))

send_bin(s, b"RFB 003.008\n")
op2, p2, rest = read_frame(s, rest)
check("RFB step 2: security types [1,1] (None) through the bridge",
      op2 == 0x2 and p2 == b"\x01\x01", "opcode=%s payload=%r" % (op2, p2))
send_bin(s, b"\x01")
op3, p3, rest = read_frame(s, rest)
check("RFB step 3: SecurityResult OK", op3 == 0x2 and p3 == b"\x00\x00\x00\x00",
      "opcode=%s payload=%r" % (op3, p3))
send_bin(s, b"\x01")
op4, p4, rest = read_frame(s, rest)
check("RFB step 4: ServerInit received through the bridge",
      op4 == 0x2 and p4 is not None and len(p4) >= 24,
      "opcode=%s serverinit_len=%s" % (op4, len(p4) if p4 else None))
s.close()

# ssh -L shape: loopback Host + a different loopback Origin port also upgrades.
s2, head2, _ = handshake(token, origin="http://127.0.0.1:%d" % OTHER)
if s2 is not None:
    s2.close()
check("loopback Host + OTHER loopback port Origin -> 101 (ssh -L/preview proxy)",
      head2.startswith(b"HTTP/1.1 101"), status_line(head2))

time.sleep(0.5)
if os.path.exists(SSH_LOG):
    log = open(SSH_LOG, "rb").read()
    check("fake ssh invoked as `-W 127.0.0.1:5900` (no host LISTEN, no guest websockify)",
          b"-W 127.0.0.1:5900" in log, "log bytes=%d" % len(log))
    check("RFB handshake seen by the real bridge/child pipe",
          b"SERVERINIT_SENT" in log and b"CLIENT_VER RFB 003.008" in log,
          "CLIENT_VER + SERVERINIT_SENT in fake-peer log")
    import subprocess
    leftover = subprocess.run(["pgrep", "-f", "fake_rfb_peer.py"],
                              capture_output=True, text=True)
    check("ssh child died when the browser socket closed (no leftover tunnel)",
          leftover.returncode == 1 and not leftover.stdout.strip(),
          "pgrep fake_rfb_peer.py rc=%s out=%r; log EOF=%s"
          % (leftover.returncode, leftover.stdout.strip(), b"EOF" in log))
else:
    print("NOTE fake ssh log %s missing" % SSH_LOG)

print("\nSUMMARY: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
