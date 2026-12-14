//! The forged-file test, replicated 1:1 under libtest, with instrumentation.
use creance_vm::pidfile::{self, Entry};

#[test]
fn replicated_forged_test() {
    let file = std::env::temp_dir()
        .join(format!("probe15b-{}", creance_vm::token()[..8].to_owned()))
        .to_string_lossy()
        .into_owned();
    let mut victim = std::process::Command::new("sleep").arg("30").spawn().unwrap();
    let forged = Entry { pid: victim.id() as i32, started: "0 0".to_owned() };
    std::fs::write(&file, serde_json::to_vec(&forged).unwrap()).unwrap();
    let readback = std::fs::read_to_string(&file).unwrap();
    println!("readback   = {readback:?}");
    println!("alive      = {}", pidfile::alive(&file));
    pidfile::stop(&file);
    std::thread::sleep(std::time::Duration::from_millis(300));
    println!("proc_alive = {}", pidfile::process_alive(victim.id() as i32));
    let status = victim.try_wait();
    println!("try_wait   = {status:?}");
    assert!(status.expect("victim queryable").is_none(), "victim was killed by a forged file");
    let _ = victim.kill();
    let _ = victim.wait();
    let _ = std::fs::remove_file(&file);
}
