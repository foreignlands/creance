#!/usr/bin/python3 -I
"""r29 independent mutation set against 30ae400 (a07aa24 code).

Each replacement is an exact literal that must match exactly once in the
copied workspace, or the variant is refused. `--check` only counts anchors.
Coverage: F-178 (n1..n5), F-181 (n6..n7), F-179 (n8..n10), F-180 (n11..n12).
n5 (the Stop arm's busy clause) is a shape the r17 set did not have.
"""
import pathlib
import sys

args = sys.argv[1:]
check = bool(args) and args[0] == "--check"
if check:
    args = args[1:]
variant, ws = (None, pathlib.Path(args[0])) if check else (args[0], pathlib.Path(args[1]))

SERVE = ws / "crates/creance/src/serve.rs"
PROBE = ws / "crates/creance-gate/src/gate/probe.rs"

SETUP_GUARD = (
    "            if let Some(said) = lifecycle_wait(ctx, Lifecycle::Setup) {\n"
    "                return (409, api::error_json(said));\n"
    "            }\n"
)
UP_GUARD = (
    "            if let Some(said) = lifecycle_wait(ctx, Lifecycle::Up) {\n"
    "                return api_bytes(409, &api::ErrorResponse { error: said.into() });\n"
    "            }\n"
)
STOP_GUARD = (
    "            if let Some(said) = lifecycle_wait(ctx, Lifecycle::Stop) {\n"
    "                return api_bytes(409, &api::ErrorResponse { error: said.into() });\n"
    "            }\n"
)
CHECK_LOCK = (
    "            // before either begins.\n"
    "            let _lifecycle = ctx.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());\n"
)
TOKEN = (
    '    method == "POST" || (method == "GET" && path.split(\'?\').next()'
    ' == Some("/api/security-check"))\n'
)
COUNT = (
    "            if observed.verdict == GuestVerdict::Slow && was_a_fault {\n"
    "                self.slow = Some((epoch, self.slow_rounds(epoch) + 1));\n"
    "            }\n"
)
STOP_BUSY = (
    "        Lifecycle::Stop => (\n"
    "            up_in_flight(ctx) || setup_in_flight(ctx),\n"
)

VARIANTS = {
    # F-178: a running check is not waited for at all.
    "n1": (SERVE, "    check_in_flight(ctx).then_some(check)\n",
           "    let _ = check_in_flight(ctx);\n    None\n"),
    # F-178: up asks but does not return what it is told.
    "n2": (SERVE, UP_GUARD, "            let _ = lifecycle_wait(ctx, Lifecycle::Up);\n"),
    # F-178: the check decides outside the lifecycle lock.
    "n3": (SERVE, CHECK_LOCK, "            // before either begins.\n"),
    # F-178: stop asks but does not return what it is told.
    "n4": (SERVE, STOP_GUARD, "            let _ = lifecycle_wait(ctx, Lifecycle::Stop);\n"),
    # F-178: stop stops waiting for a create/start in flight.
    "n5": (SERVE, STOP_BUSY, "        Lifecycle::Stop => (\n            false,\n"),
    # F-181: the report's GET no longer asks for the token.
    "n6": (SERVE, TOKEN, '    method == "POST"\n'),
    # F-181: everything asks for the token (the over-broad direction).
    "n7": (SERVE, TOKEN, "    true\n"),
    # F-179: a path that answers once starts the count over again.
    "n8": (PROBE, COUNT,
           COUNT + "            else if observed.verdict == GuestVerdict::Route {\n"
                   "                self.slow = Some((epoch, 0));\n            }\n"),
    # F-179: a slow with no fault before it counts as a round.
    "n9": (PROBE, "            let was_a_fault = self.confirming(epoch);\n",
           "            let was_a_fault = true;\n"),
    # F-179: the shape is named one round later.
    "n10": (PROBE, "            &if f.slow_rounds >= policy.slow_rounds {\n",
            "            &if f.slow_rounds > policy.slow_rounds {\n"),
    # F-180: the named line asserts a duration again.
    "n11": (PROBE, "是探测五秒内没走通、二十秒内才走通。环境里",
            "都是探测要等二十秒左右才走通。环境里"),
    # F-180: the mild line asserts a duration again.
    "n12": (PROBE, "（探测五秒内没走通、二十秒内才走通）",
            "（探测要等二十秒左右才走通）"),
}

if check:
    bad = 0
    for name in sorted(VARIANTS):
        path, old, _ = VARIANTS[name]
        n = path.read_text(encoding="utf-8").count(old)
        print(f"{name}: {n}")
        bad += n != 1
    sys.exit(1 if bad else 0)

if variant == "clean":
    sys.exit(0)
if variant == "list":
    print(" ".join(sorted(VARIANTS)))
    sys.exit(0)
path, old, new = VARIANTS[variant]
text = path.read_text(encoding="utf-8")
if text.count(old) != 1:
    sys.exit(f"{variant}: {path.name}: the literal matches {text.count(old)} times, not once")
path.write_text(text.replace(old, new), encoding="utf-8")
