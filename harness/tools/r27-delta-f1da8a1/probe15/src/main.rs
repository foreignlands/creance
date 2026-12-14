//! Measures whether pidfile::stop kills a victim named by a FORGED pid
//! file (start token that names nobody): the discipline FINDING-021 pinned.
use creance_vm::pidfile::{self, Entry};
use std::process::Command;

fn main() {
    let dir = std::env::temp_dir().join(format!("probe15-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let file = dir.join("forge.pid");
    let mut victim = Command::new("sleep").arg("30").spawn().unwrap();
    let forged = Entry { pid: victim.id() as i32, started: "0 0".to_owned() };
    std::fs::write(&file, serde_json__to_vec(&forged)).unwrap();
    println!("alive(forged)      = {}", pidfile::alive(file.to_str().unwrap()));
    pidfile::stop(file.to_str().unwrap());
    std::thread::sleep(std::time::Duration::from_millis(300));
    println!("victim_alive_after = {}", pidfile::process_alive(victim.id() as i32));
    let st = victim.try_wait();
    println!("try_wait           = {:?}", st.map(|s| s.map(|_| "exited")));
    let _ = victim.kill();
    let _ = victim.wait();
    let _ = std::fs::remove_dir_all(&dir);
}

// serde without the dependency: hand-roll the same JSON Entry writes.
fn serde_json__to_vec(e: &Entry) -> Vec<u8> {
    format!("{{\"pid\":{},\"started\":\"{}\"}}", e.pid, e.started).into_bytes()
}
