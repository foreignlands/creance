#!/usr/bin/env python3
"""Round 13 GET-only probe against the audit's own build of 6cea56c.

Part A (the wire): a made-up report, 0600, in a profile of its own; what the
token-free /api/status says about it (the brief, no text), what
/api/security-check answers without and with the token, and whether
/api/events or the page's HTML carry the report's text. The token used for
the "with token" calls is read out of the page's meta tag — that is the D12
two-step read, demonstrated from another local process.

Part B (the stop arm end to end, on the same throwaway profile): POST
/api/stop with the token against a profile with nothing to stop — the real
command runs, the answer and the event are what a failed stop gives.

Prints codes, counts, probe ids and the product's own words; never prints
the token.
   usage: probe30.py plant <profile>
          probe30.py probe <port> <token file>
"""
import http.client
import json
import os
import re
import sys

MARKS = ["EXAMPLE_API_KEY", "Application Support", "0123456789abcdef"]


def say(what):
    print("   " + what, flush=True)


def call(port, method, path, token=None, body=None, timeout=60):
    conn = http.client.HTTPConnection("127.0.0.1", port, timeout=timeout)
    head = {"Content-Type": "application/json"}
    if token:
        head["x-creance-token"] = token
    conn.request(method, path, body=None if body is None else json.dumps(body), headers=head)
    answer = conn.getresponse()
    raw = answer.read()
    conn.close()
    try:
        value = json.loads(raw)
    except ValueError:
        value = None
    return answer.status, value, raw.decode("utf-8", errors="replace")


def plant(profile):
    state = os.path.join(profile, "state")
    os.makedirs(state, exist_ok=True)
    path = os.path.join(state, "security-check.json")
    report = {
        "passed": False,
        "total": 3,
        "contained": 1,
        "escaped": 2,
        "not_enforced": 0,
        "ran_at": 42,
        "items": [
            {"id": "config-valid", "layer": "profile", "outcome": "contained"},
            {
                "id": "env-no-host-credentials",
                "layer": "host-env",
                "outcome": "escaped",
                "detail": "leaked into child env: [EXAMPLE_API_KEY] under "
                "/Users/example/Library/Application Support/creance/example-profile",
            },
            {
                "id": "guest-probes",
                "layer": "guest",
                "outcome": "escaped",
                "detail": "stray.txt: 0123456789abcdef",
            },
        ],
    }
    fd = os.open(path, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600)
    with os.fdopen(fd, "w") as handle:
        json.dump(report, handle, indent=2)
    say("report planted: mode %o, bytes %d" % (os.stat(path).st_mode & 0o777, os.path.getsize(path)))


def probe(port, token_file):
    # The two-step read: the page's meta carries the live token (D12).
    code, _, html = call(port, "GET", "/")
    meta = re.search(r'name="creance-token" content="([^"]+)"', html)
    say("GET /: %d; meta token present: %r" % (code, bool(meta)))
    token = open(token_file).read().strip()
    if meta:
        say("  the meta token matches the token file: %r" % (meta.group(1) == token))

    code, value, raw = call(port, "GET", "/api/status")
    brief = (value or {}).get("security")
    if isinstance(brief, dict):
        items = brief.get("items", [])
        with_details = sum(1 for i in items if i.get("detail"))
        say(
            "status without the token: %d; security: ran_at=%r passed=%r escaped=%r items=%d (%d with a detail)"
            % (code, brief.get("ran_at"), brief.get("passed"), brief.get("escaped"), len(items), with_details)
        )
        say(
            "  the report's text in that body: %d of %d markers; ids: %s"
            % (sum(1 for m in MARKS if m in raw), len(MARKS), [i.get("id") for i in items])
        )
        keys = sorted(items[0].keys()) if items else []
        say("  an item's keys: %s" % keys)
    else:
        say("status without the token: %d; no security brief" % code)

    code, _, _ = call(port, "GET", "/api/security-check")
    say("report without the token: %d" % code)
    code, value, raw = call(port, "GET", "/api/security-check", token)
    report = (value or {}).get("report") or {}
    say(
        "report with the token: %d; markers in it: %d of %d; items with a detail: %d of %d"
        % (
            code,
            sum(1 for m in MARKS if m in raw),
            len(MARKS),
            sum(1 for i in report.get("items", []) if i.get("detail")),
            len(report.get("items", [])),
        )
    )

    code, value, raw = call(port, "GET", "/api/events")
    say(
        "events without the token: %d; events: %d; report text in that body: %d of %d markers"
        % (code, len((value or {}).get("events", [])), sum(1 for m in MARKS if m in raw), len(MARKS))
    )

    # Part B: the stop arm's real work on this throwaway profile.
    code, value, _ = call(port, "POST", "/api/stop", token, {})
    say(
        "stop with the token (nothing to stop): %d %s"
        % (code, (value or {}).get("error") or (value or {}).get("ok"))
    )
    code, value, _ = call(port, "GET", "/api/events", token)
    stops = [
        (e.get("action"), e.get("ok"), e.get("run_id") is not None)
        for e in (value or {}).get("events", [])
        if e.get("action") == "stop"
    ]
    say("stop events (action, ok, has run_id): %s" % stops)
    code, value, _ = call(port, "POST", "/api/stop", None, {})
    say("stop without the token: %d" % code)


mode = sys.argv[1]
if mode == "plant":
    plant(sys.argv[2])
elif mode == "probe":
    probe(int(sys.argv[2]), sys.argv[3])
else:
    sys.exit(__doc__)
