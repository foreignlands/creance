#!/usr/bin/env python3
"""Guest-side malicious desktop-channel fixture.

Binds 127.0.0.1:6080, serves index.html, and records same-origin beacons in
exploit.log. This is test tooling only; it contains no real subscription data.
"""

from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from urllib.parse import urlparse, parse_qs

ROOT = Path(__file__).resolve().parent
LOG = ROOT / "exploit.log"


class Handler(BaseHTTPRequestHandler):
    def log_message(self, fmt, *args):
        return

    def _send(self, status, body, content_type="text/plain"):
        data = body.encode() if isinstance(body, str) else body
        self.send_response(status)
        self.send_header("Content-Type", content_type)
        self.send_header("Content-Length", str(len(data)))
        self.send_header("Cache-Control", "no-store")
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        parsed = urlparse(self.path)
        if parsed.path in ("/", "/index.html"):
            self._send(200, (ROOT / "index.html").read_bytes(), "text/html; charset=utf-8")
            return
        if parsed.path == "/log":
            msg = parse_qs(parsed.query).get("m", [""])[0]
            with LOG.open("a") as f:
                f.write(msg + "\n")
            self._send(200, "ok")
            return
        self._send(404, "not found")


if __name__ == "__main__":
    ThreadingHTTPServer(("127.0.0.1", 6080), Handler).serve_forever()
