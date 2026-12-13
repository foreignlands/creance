#!/usr/bin/env python3
"""R19 layer-2: run the real Rust desktop bridge against a fake ssh/RFB peer.

The shell wrapper (test_bridge_ws.sh) installs a fake `limactl` and a fake
`ssh` on PATH; this client then does the browser side with a permissive raw
WebSocket implementation (it deliberately ignores the server's unrequested
Sec-WebSocket-Protocol, which is the F-133 browser defect).
argv: PORT SERVE_PID
"""
import base64
import http.client
import json
import os
import re
import socket
import struct
import subprocess
import sys
import time

PORT = int(sys.argv[1])
SERVE_PID = sys.argv[2]
TOKEN = None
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
    return re.search(rb'<meta name="creance-token" content="([0-9a-f]+)">', body).group(1).decode()


def handshake(token):
    key = base64.b64encode(os.urandom(16)).decode()
    req = ("GET /api/desktop-ws?token=%s HTTP/1.1\r\nHost: 127.0.0.1:%d\r\n"
           "Origin: http://127.0.0.1:%d\r\nUpgrade: websocket\r\nConnection: Upgrade\r\n"
           "Sec-WebSocket-Key: %s\r\nSec-WebSocket-Version: 13\r\n\r\n"
           % (token, PORT, PORT, key))
    s = socket.create_connection(("127.0.0.1", PORT), timeout=6)
    s.sendall(req.encode())
    buf = b""
    while b"\r\n\r\n" not in buf:
        d = s.recv(4096)
        if not d:
            break
        buf += d
    head, rest = (buf.split(b"\r\n\r\n", 1) + [b""])[:2]
    return s, head, rest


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


def send_binary(s, payload):
    mask = os.urandom(4)
    hdr = bytes([0x82]) + (bytes([0x80 | len(payload)]) if len(payload) < 126
                          else bytes([0x80 | 126]) + struct.pack(">H", len(payload)))
    s.sendall(hdr + mask + bytes(b ^ mask[i % 4] for i, b in enumerate(payload)))


TOKEN = page_token()
s, head, rest = handshake(TOKEN)
head_s = head.decode(errors="replace")
check("bridge WS handshake -> 101", head_s.startswith("HTTP/1.1 101"), head_s.splitlines()[0] if head_s else "no response")
check("bridge 101 carries unrequested Sec-WebSocket-Protocol: binary (F-133 browser trap)",
      "sec-websocket-protocol: binary" in head_s.lower(), "browsers must reject this")

op, payload, rest = read_frame(s, rest)
check("guest->browser pump: fake RFB greeting arrives as WS binary frame",
      op == 0x2 and payload == b"RFB 003.008\n", "opcode=%s payload=%r" % (op, payload))

send_binary(s, b"CLIENT-HELLO")
op2, payload2 = None, None
for _ in range(3):
    op2, payload2, rest = read_frame(s, rest)
    if op2 is not None:
        break
check("browser->bridge->ssh stdin: client frame echoed back (bidirectional data path)",
      payload2 == b"CLIENT-HELLO", "opcode=%s payload=%r" % (op2, payload2))

time.sleep(0.2)
lsof = subprocess.run(["lsof", "-nP", "-a", "-p", SERVE_PID, "-iTCP", "-sTCP:LISTEN"],
                      capture_output=True, text=True).stdout
check("bridge adds NO host listening port (serve LISTEN = its own HTTP port only)",
      lsof.count("LISTEN") == 1 and (":%d" % PORT) in lsof, lsof.replace("\n", " | ")[:240])

s.sendall(bytes([0x88, 0x82]) + b"\x00\x00\x00\x00" + b"\x03\xe8")
time.sleep(0.8)
s.close()
sshlog = "/tmp/creance-r19/fake-ssh.log"
placeholder = os.environ.get("R19_SSH_LOG", "")
if placeholder and os.path.exists(placeholder):
    fake = open(placeholder, "rb").read()
    check("fake ssh got `-W 127.0.0.1:5900` and the client bytes",
          b"-W 127.0.0.1:5900" in fake and b"STDIN CLIENT-HELLO" in fake,
          fake.replace(b"\n", b" | ")[:280].decode(errors="replace"))
    pg = subprocess.run(["pgrep", "-f", "shim/ssh"], capture_output=True, text=True)
    check("bridge killed its ssh child when the browser WS closed (no leftover process)",
          pg.returncode == 1 and not pg.stdout.strip(), "pgrep shim/ssh rc=%s out=%r" % (pg.returncode, pg.stdout.strip()))

# wrong token cannot establish the bridge
s2, head2, _ = handshake("deadbeef")
check("wrong token -> no 101", not head2.startswith(b"HTTP/1.1 101"), "resp=%r" % head2[:60])
s2.close()

print("\nSUMMARY: %d/%d checks passed" % (sum(RESULTS), len(RESULTS)))
sys.exit(0 if all(RESULTS) else 1)
