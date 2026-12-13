// Probe: does guest_script_within() distinguish a script's exit status?
// The transport it stands in for is limactl/ssh; locally `sh -s` behaves the
// same for the parts under test (write stdin, wait bounded, collect stdout).
fn main() {
    // 1. A script that finishes quickly and exits 3.
    let r = creance_vm::vm::guest_script_within(
        "unused", "unused", "sleep 0.3; echo partial; exit 3",
        std::time::Duration::from_secs(10),
    );
    println!("nonzero-exit -> {:?}", r);
    // 2. The shape of a real material push whose material write fails but
    //    whose last arm is `|| true`-guarded: exit 0, Ok, marker-worthy.
    let push = "umask 077; printf 'PORT=x\\n' > \"$HOME/.creance-gate\"; systemctl --user restart nope 2>/dev/null || true";
    let home = "/nonexistent-home-for-probe";
    let script = format!("HOME={}; export HOME; {}", home, push);
    let r2 = std::process::Command::new("sh").arg("-s")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn().map(|mut c| {
            use std::io::Write;
            c.stdin.take().unwrap().write_all(script.as_bytes()).unwrap();
            c.wait_with_output().unwrap()
        }).unwrap();
    println!("masked-failure script exit status = {:?}", r2.status.code());
    println!("file landed: {}", std::path::Path::new(&format!("{home}/.creance-gate")).exists());
}
