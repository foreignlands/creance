//! R6 只保留 H1 的解析输入对照。闸门和运行指纹由工作区合同测试覆盖。
use std::sync::atomic::{AtomicUsize, Ordering};

static FAILURES: AtomicUsize = AtomicUsize::new(0);

fn check(label: &str, ok: bool, detail: &str) {
    if ok {
        println!("  PASS  {label}");
    } else {
        println!("  FAIL  {label}  ({detail})");
        FAILURES.fetch_add(1, Ordering::Relaxed);
    }
}

fn finished() -> i32 {
    let n = FAILURES.load(Ordering::Relaxed);
    if n == 0 {
        println!("probe: all observations matched predictions");
        0
    } else {
        println!("probe: {n} deviation(s)");
        1
    }
}

// ---------------------------------------------------------------- H1

fn h1_parse_trace_matrix() {
    println!("H1 parse_trace malformed-body matrix (real fn)");
    use creance::evidence::parse_trace;

    let ok = |s: &str| parse_trace(s).is_ok();

    // 期望 fail-closed 的畸形
    check("BOM-prefixed ip key", !ok("\u{feff}ip=8.8.8.8\nloc=US\n"), "BOM 应使键不匹配→缺 ip→Err");
    check("leading-space key", !ok(" ip=8.8.8.8\nloc=US\n"), "键前导空格→不匹配→Err");
    check("uppercase key IP=", !ok("IP=8.8.8.8\nloc=US\n"), "键大小写敏感→Err");
    check("v6 ip", !ok("ip=2001:db8::1\nloc=US\n"), "v6 不接受");
    check("3-letter loc", !ok("ip=8.8.8.8\nloc=usa\n"), "loc 必须 2 字母");
    check("loc ZZ", ok("ip=8.8.8.8\nloc=ZZ\n"), "ZZ 在 parse 层接受（拒绝在 check_exit_country）");
    check("loc zz lowercase", ok("ip=8.8.8.8\nloc=zz\n"), "小写会 to_ascii_uppercase");
    check("value with trailing junk", !ok("ip=8.8.8.8 x\nloc=US\n"), "值内空格→IPv4 解析失败");
    check("no '=' line only", !ok("garbage\n"), "无 ip/loc→Err");
    check("empty body", !ok(""), "空 body→Err");
    check("unicode loc (non-ascii 2 bytes)", !ok("ip=8.8.8.8\nloc=µs\n"), "µs=3 字节→len!=2→Err");
    // 宽松面（记录，不判安全）
    check("value leading space ok", ok("ip= 8.8.8.8\nloc=US\n"), "值前导空格 trim 后接受（宽松点）");
    check("CRLF ok", ok("ip=8.8.8.8\r\nloc=US\r\n"), "lines() 剥 \r");
    // last-wins 重复键：解析层行为（伪造者本就控制全文，无安全增量）
    let dup = parse_trace("ip=1.1.1.1\nloc=CN\nip=8.8.8.8\nloc=US\n").unwrap();
    check("duplicate keys last-wins", dup.ip == "8.8.8.8" && dup.country_code == "US",
        "重复键后者覆盖前者（攻击者控制全文，无安全增量，仅记录语义）");
    // 大输入：request_bounded 64KiB 截断在传输层；parse 层喂 1MiB 应仍可控
    let big = format!("ip=8.8.8.8\nloc=US\n{}", "x=1\n".repeat(200_000));
    check("huge body parse ok (bounded upstream)", ok(&big), "parse 不设上限（传输层 64KiB 兜底）");
}

fn main() {
    h1_parse_trace_matrix();
    std::process::exit(finished());
}
