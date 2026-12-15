//! Measures what descriptors the child of `Pty::spawn` holds on the slave.
//! The parent keeps no slave descriptor (tested in pty.rs); whether the
//! CHILD ends up with duplicates beyond fd 0/1 — its slave was opened
//! without O_CLOEXEC by raw libc::open, so fork+exec may leak copies — is
//! what this prints. Read-only observation, no product code changed.
use std::io::Read;

fn main() {
    let pty = creance_vm::pty::Pty::open(80, 24).expect("open pty");
    let mut cmd = std::process::Command::new("/bin/sh");
    cmd.arg("-c")
        // lsof -F n: `p<pid>` then `n<path>` lines; count paths that are the
        // slave device, and list fd/type/name per line for the record.
        .arg("lsof -a -p $$ -F n 2>/dev/null | grep '^n/dev/tty' ; echo ---END---");
    let mut child = pty.spawn(cmd).expect("spawn");
    let mut reader = pty.try_clone().expect("clone master");
    let mut out = Vec::new();
    let mut buf = [0u8; 512];
    loop {
        match reader.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => out.extend_from_slice(&buf[..n]),
        }
    }
    let _ = child.wait();
    let text = String::from_utf8_lossy(&out);
    let slave_paths = text
        .lines()
        .filter(|l| l.starts_with('n') && l.contains("/dev/ttys"))
        .count();
    println!("child-side slave descriptors: {}", slave_paths);
    println!("raw: {:?}", text);
}
