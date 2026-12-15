#!/usr/bin/env python3
"""Round 13 independent mutations on the pinned commit 6cea56c.

m1/m2/m4/m9/m11 redo five of the main session's r19 l-shapes (l1, l2, l4,
l9, l11) from the same exact literals. s1/s2 are shapes r19 does not have
(run_stop's catch removed; the stop arm asking as the wrong kind). s3 is a
deliberate blind-spot probe: the stop arm's attach answer is not covered by
any test that can run without a real stop, so s3 is expected to SURVIVE —
that is the point, and it is recorded as such.

Every replacement is an exact literal and must match exactly once, or the
variant is refused. Usage: mutate30.py <variant> <ws> | revert <ws>
"""
import pathlib
import shutil
import sys

args = sys.argv[1:]
mode = args[0]

SERVE_RELPATH = "crates/creance/src/serve.rs"

END_RUN = (
    "    finish_job_run(\n        &ctx.events,\n        &ctx.stop_state,\n"
    '        "stop",\n        run_id,\n        i32::from(status != 200),\n        value.clone(),\n    );\n'
)
CATCH = (
    "    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(stop));\n"
)
STOP_BEGIN = (
    "            let begun = lifecycle_begin(ctx, Lifecycle::Stop, || begin_job(&ctx.stop_state));"
)
STOP_ATTACH = (
    "                        202,\n"
    "                        &api::AcceptedResponse {\n"
    "                            accepted: true,\n"
    "                            already_running: Some(true),\n"
    "                            run_id: Some(run_id),\n"
    "                        },\n"
    "                    );\n"
    "                }\n"
    "                Ok((run_id, false)) => run_id,"
)

VARIANTS = {
    # l1 redone: the seam does not take the lifecycle lock.
    "m1": [(
        "    let _lifecycle = ctx.lifecycle_lock.lock().unwrap_or_else(|e| e.into_inner());\n"
        "    match lifecycle_wait(ctx, action) {",
        "    match lifecycle_wait(ctx, action) {",
    )],
    # l2 redone: what is told to wait begins anyway.
    "m2": [(
        "        Some(said) => Err(said),",
        "        Some(said) => {\n            let _ = said;\n            Ok(begin())\n        },",
    )],
    # l4 redone: a check does not wait for a stop.
    "m4": [(
        '                (Stop, "环境正在停止；等它完成再做安全检查"),',
        '                (Setup, "环境正在停止；等它完成再做安全检查"),',
    )],
    # l9 redone: the stop arm marks nothing.
    "m9": [(
        STOP_BEGIN,
        "            let begun = lifecycle_begin(ctx, Lifecycle::Stop, || (0u64, false));",
    )],
    # l11 redone: the stop's run is never ended.
    "m11": [(END_RUN, "    let _ = (run_id, status);\n")],
    # s1, own: the stop's panic is no longer caught — a panicked stop would
    # leave the run marked and the request thread dead.
    "s1": [(
        CATCH
        + "    let (status, value) =\n"
        + '        outcome.unwrap_or_else(|_| (409, api::error_json("停止异常退出；详情见 workbench 日志")));\n',
        "    let (status, value) = stop();\n",
    )],
    # s2, own: the stop arm asks as a check (wrong kind, same mark).
    "s2": [(
        STOP_BEGIN,
        "            let begun = lifecycle_begin(ctx, Lifecycle::Check, || begin_job(&ctx.stop_state));",
    )],
    # s3, own, blind-spot probe: the second stop's attach answer loses the
    # run id. Expected to survive: no test reaches the stop arm's attach
    # branch without running a real stop.
    "s3": [(STOP_ATTACH, STOP_ATTACH.replace("run_id: Some(run_id),", "run_id: None,"))],
}


def main() -> int:
    ws = pathlib.Path(args[1])
    serve = ws / SERVE_RELPATH
    pristine = ws.parent / "pristine-serve.rs"
    if mode == "revert":
        shutil.copyfile(pristine, serve)
        print("reverted")
        return 0
    variant = mode
    if variant not in VARIANTS:
        print(f"unknown variant {variant}")
        return 2
    if not pristine.exists():
        shutil.copyfile(serve, pristine)
    text = serve.read_text()
    for old, new in VARIANTS[variant]:
        count = text.count(old)
        if count != 1:
            print(f"{variant}: anchor matches {count} times, refused: {old[:60]!r}")
            return 1
        text = text.replace(old, new)
    serve.write_text(text)
    print(f"{variant}: applied")
    return 0


sys.exit(main())
