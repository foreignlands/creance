//! The shell's command routing can be checked without starting a webview.

#[path = "../../../app/src/lifecycle.rs"]
mod lifecycle;
#[path = "../../../app/src/tooltip/text.rs"]
mod tooltip_text;

use creance::api::{CoreState, StoreState};
use creance::lifecycle::{Environment, Operation, acquire};
use std::{fs, path::Path, process::Command};

const SHELL: &str = include_str!("../../../app/src/main.rs");

#[test]
fn desktop_requests_invoke_one_shared_operation_with_default_stop_cleanup() {
    let mut calls = Vec::new();
    let mut execute = |operation| {
        calls.push(operation);
        Ok(())
    };
    assert_eq!(lifecycle::up(&mut execute), 0);
    assert_eq!(lifecycle::stop(execute), 0);
    assert!(matches!(
        calls.as_slice(),
        [Operation::Up, Operation::Stop { keep_proxy: false },]
    ));
}

#[test]
fn busy_desktop_operations_use_the_bound_profile_and_only_report_safe_failures() {
    // Run in a child so even a regression to ambient config resolution
    // cannot pick up a user's environment. Neither path has any VM tools.
    const CHILD: &str = "CREANCE_DESKTOP_TEST_CHILD";
    let Some(root) = std::env::var_os(CHILD) else {
        let root = std::env::temp_dir().join(format!("desktop-private-{}", creance_vm::token()));
        fs::create_dir(&root).unwrap();
        let output = Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "busy_desktop_operations_use_the_bound_profile_and_only_report_safe_failures",
                "--nocapture",
            ])
            .env(CHILD, &root)
            .env("CREANCE_CONFIG", root.join("ambient/config.json"))
            .env("PATH", root.join("no-tools"))
            .output()
            .unwrap();
        let errors = String::from_utf8_lossy(&output.stderr);
        assert!(output.status.success(), "{errors}");
        assert_eq!(errors.matches("creance: ").count(), 2);
        assert!(!errors.contains("desktop-private-"));
        assert!(!root.join("ambient").exists());
        fs::remove_dir_all(root).unwrap();
        return;
    };

    let root = Path::new(&root);
    assert_eq!(root.parent(), Some(std::env::temp_dir().as_path()));
    assert_eq!(
        Path::new(Environment::current().profile()),
        root.join("ambient")
    );
    let config = root.join("selected/custom.json");
    let bound = Environment::from_config(config.to_str().unwrap());
    assert_eq!(Path::new(bound.profile()), root.join("selected"));
    assert_eq!(Path::new(bound.config_path()), config);
    creance_vm::config::write_private_config(
        bound.config_path(),
        &creance_vm::config::default_config(),
    )
    .unwrap();
    let _guard = acquire(bound.profile(), "fixture").unwrap();
    let mut expected = Vec::new();
    let mut execute = |operation| {
        let failure = bound.execute(operation).unwrap_err();
        assert!(!failure.summary().is_empty());
        assert_ne!(failure.exit_code(), 0);
        expected.push(failure.exit_code());
        Err(failure)
    };
    let codes = [lifecycle::up(&mut execute), lifecycle::stop(execute)];
    assert_eq!(codes.as_slice(), expected);
}

#[test]
fn the_shell_binds_one_environment_for_serve_and_its_existing_commands() {
    assert!(
        !SHELL.contains("creance_vm::vm::stop_vm("),
        "IPC bypassed stop cleanup"
    );
    assert!(
        !SHELL.contains("creance::cmds::cmd_up("),
        "IPC re-read the ambient profile"
    );
    assert_eq!(SHELL.matches("Environment::current()").count(), 1);
    let bind = SHELL.find("Environment::current()").unwrap();
    for helper in ["log_relay_proxy(", "stdio_bridge(", "gate_daemon("] {
        assert!(SHELL.find(helper).unwrap() < bind);
    }
    let compact: String = SHELL.split_whitespace().collect();
    assert!(compact.contains("creance::serve::Workbench::bind(environment.clone(),0)"));
    assert!(compact.contains(".manage(environment)"));
    assert!(compact.contains("environment.desktop_lock()"));
    assert!(compact.contains("std::process::exit(lifecycle::exit_code(Err(e)))"));
    assert!(compact.contains("server.run()"));
    assert!(compact.contains("lifecycle::gate_daemon(&args,creance_gate::gate::run_daemon)"));
    assert!(
        compact.contains(r#"#[cfg(debug_assertions)]letweb_url=std::env::var("CREANCE_WEB_URL")"#)
    );
    assert_eq!(SHELL.matches("#[tauri::command]").count(), 3);
    for name in ["creance_up", "creance_stop", "proxy_start"] {
        assert!(compact.contains(&format!(
            "fn{name}(environment:tauri::State<'_,Environment>)->i32"
        )));
    }
    assert!(compact.contains("lifecycle::up(|operation|environment.execute(operation))"));
    assert!(compact.contains("lifecycle::stop(|operation|environment.execute(operation))"));
    assert!(compact.contains("\"stop\"=>stop_core("));
    assert!(!SHELL.contains("creance_proxy::start_with_revocation("));
    assert!(!SHELL.contains("creance_proxy::service::stop("));
    assert!(SHELL.contains("Operation::ProxyStart"));
    assert!(SHELL.contains("Operation::ProxyStop"));
}

#[cfg(target_os = "linux")]
#[test]
fn reopening_only_wakes_the_locked_desktop_and_shares_the_tray_show_action() {
    let compact: String = SHELL.split_whitespace().collect();
    let lock = compact.find("environment.desktop_lock()").unwrap();
    let wake = compact.find("focus::request(&environment)").unwrap();
    let bind = compact.find("Workbench::bind(").unwrap();
    assert!(lock < wake && wake < bind);
    assert!(compact[lock..wake].contains("e.public().category==Category::Busy"));
    assert!(compact.contains("focus::watch("));
    assert!(compact.contains(r#""show"=>show_main(app)"#));
    assert!(compact.contains("w.show()"));
    assert!(compact.contains("w.unminimize()"));
    assert!(compact.contains("w.set_focus()"));
}

#[test]
fn unsupported_linux_tray_tooltips_cannot_start_a_status_poll() {
    let compact: String = SHELL.split_whitespace().collect();
    assert!(compact.contains(r#"#[cfg(not(target_os="linux"))]modtooltip;"#));
    assert!(compact.contains(r#"#[cfg(not(target_os="linux"))]tooltip::start("#));
    for poll in ["GET /api/status", ".tooltip(", ".set_tooltip("] {
        assert!(!SHELL.contains(poll), "unconditional tray work: {poll}");
    }
}

#[test]
fn the_tray_cannot_infer_a_stopped_service_from_a_failed_check() {
    const TOOLTIP: &str = include_str!("../../../app/src/tooltip.rs");
    assert!(
        !TOOLTIP.contains("v[\"core_running\"]"),
        "a failed probe still displays stopped"
    );
    assert!(TOOLTIP.contains("core_state"));
    assert!(TOOLTIP.contains("store_state"));
    let unknown = tooltip_text::tray_tip(CoreState::Unknown, StoreState::Unknown, 0, "work");
    assert_eq!(unknown, "creance — 核心状态未知 · 节点 未知 · work");
    let empty = tooltip_text::tray_tip(CoreState::Unknown, StoreState::Empty, 0, "work");
    assert_eq!(empty, "creance — 核心状态未知 · 节点 0 · work");
    let running = tooltip_text::tray_tip(CoreState::Running, StoreState::Loaded, 3, "work");
    assert_eq!(running, "creance — 核心运行中 · 节点 3 · work");
}

#[test]
fn desktop_daemon_is_dispatched_once_with_the_original_arguments() {
    let mut calls = 0;
    let mut invoke =
        |profile: &str, instance: &str, config: &str, instance_dir: &str, port: u16| {
            assert_eq!(
                (profile, instance, config, instance_dir, port),
                (
                    "/tmp/a b",
                    "instance",
                    "/tmp/a b/other.json",
                    "/tmp/a b/vm",
                    30017
                )
            );
            calls += 1;
            7
        };
    let mut args = [
        "app",
        "gate-daemon",
        "/tmp/a b",
        "instance",
        "/tmp/a b/other.json",
        "/tmp/a b/vm",
        "30017",
    ]
    .map(String::from);
    assert_eq!(lifecycle::gate_daemon(&args, &mut invoke), Some(7));
    assert_eq!(lifecycle::gate_daemon(&args[..6], &mut invoke), Some(2));
    args[6] = "65536".into();
    assert_eq!(lifecycle::gate_daemon(&args, &mut invoke), Some(2));
    assert_eq!(lifecycle::gate_daemon(&args[..1], &mut invoke), None);
    assert_eq!(calls, 1);
}

#[test]
fn desktop_lock_is_exclusive_from_the_very_first_launch() {
    let root = std::env::temp_dir().join(format!("fresh-app-{}", creance_vm::token()));
    let env = Environment::from_config(root.join("new/config.json").to_str().unwrap());
    let first = env.desktop_lock().unwrap();
    assert!(env.desktop_lock().is_err());
    assert!(!Path::new(env.config_path()).exists());
    let mutation = acquire(env.profile(), "setup").unwrap();
    drop(mutation);
    drop(first);
    drop(env.desktop_lock().unwrap());
    let lock = root.join("new/app.lock");
    fs::remove_file(&lock).unwrap();
    std::os::unix::fs::symlink(root.join("sentinel"), &lock).unwrap();
    assert!(env.desktop_lock().is_err());
    assert!(!root.join("sentinel").exists());
    fs::remove_dir_all(root).unwrap();
}
