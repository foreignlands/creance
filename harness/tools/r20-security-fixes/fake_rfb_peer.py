#!/usr/bin/env python3
"""R20 fake OpenSSH peer for the layer-2 bridge test. NOT real ssh, NOT Xvnc.

Installed by run_all.sh as `$SHIM/ssh` (via a /bin/sh wrapper). When invoked
with `-W` (the only invocation the desktop bridge makes) it speaks a minimal
RFB 3.8 no-auth server on stdin/stdout, so the browser-side noVNC client can
complete a real RFB handshake through the real Rust bridge:

    browser WS -> serve /api/desktop-ws -> Rust bridge -> this fake ssh -W -> RFB bytes

What is faked: the `limactl list --json` instance list (a separate shim) and
this RFB server (a real guest would run Xvnc and send a real framebuffer).
What is real: the serve process, token injection, WebSocket handshake/frames,
the bridge code under test, the `ssh -W 127.0.0.1:5900` invocation shape, and
the browser + noVNC client. F-137 (real Xvnc/RFB end-to-end) remains unverified.
"""
import os
import struct
import sys

log_path = os.environ.get("R20_SSH_LOG", "/tmp/creance-r20-fake-ssh.log")
log = open(log_path, "ab", buffering=0)
args = sys.argv[1:]
log.write(("ARGS " + " ".join(args) + "\n").encode())

if "-W" not in args:
    log.write(b"UNEXPECTED_NON_W_INVOCATION\n")
    sys.exit(1)


def rd(n):
    buf = b""
    while len(buf) < n:
        chunk = os.read(0, n - len(buf))
        if not chunk:
            raise EOFError
        buf += chunk
    return buf


def wr(data):
    os.write(1, data)


try:
    wr(b"RFB 003.008\n")                     # ServerProtocolVersion
    version = rd(12)                         # ClientProtocolVersion
    log.write(b"CLIENT_VER " + version + b"\n")
    wr(bytes([1, 1]))                        # one security type: None
    selected = rd(1)                         # client selects None
    log.write(b"SEC_SELECTED " + selected.hex().encode() + b"\n")
    wr(struct.pack(">I", 0))                 # SecurityResult = OK
    rd(1)                                    # ClientInit (shared flag)
    pf = struct.pack(">BBBBHHHBBB3x", 32, 24, 0, 1, 255, 255, 255, 16, 8, 0)
    name = b"r20-fake-rfb"
    wr(struct.pack(">HH", 16, 16) + pf + struct.pack(">I", len(name)) + name)
    log.write(b"SERVERINIT_SENT\n")
    while True:                              # drain client messages until EOF
        chunk = os.read(0, 4096)
        if not chunk:
            break
        log.write(b"CLIENT " + chunk[:40] + b"\n")
    log.write(b"EOF\n")
except EOFError:
    log.write(b"EOF_BEFORE_HANDSHAKE\n")
