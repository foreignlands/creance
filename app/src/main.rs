//! creance desktop shell — a thin Tauri window over `creance::serve`.
//!
//! 壳不重新发明 UI：进程内起 workbench 的 127.0.0.1 服务，窗口指过去；
//! 托盘轮询 /api/status 呈现存活态并给出真正的动作菜单；IPC 命令直调
//! creance-vm 的 `i32` 面（与 CLI 同一条代码路径，不做第二条逻辑线）。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

fn profile() -> String {
    let path = creance_vm::config::config_path();
    Path::new(&path)
        .parent()
        .map(|p| p.to_string_lossy().into_owned())
        .unwrap_or_else(|| ".".to_owned())
}

fn status_get(port: u16) -> Option<serde_json::Value> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    s.write_all(b"GET /api/status HTTP/1.0\r\n\r\n").ok()?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let body = text.split("\r\n\r\n").nth(1)?;
    serde_json::from_str(body).ok()
}

fn start_core() {
    let profile = profile();
    if let Err(e) = creance_proxy::start_managed(&profile, &creance_vm::config::config_path()) {
        eprintln!("creance: {e}");
    }
}

fn stop_core() {
    let profile = profile();
    let _ = creance_gate::gate::close_gates(&profile);
    let _ = creance_proxy::service::stop(&profile);
}

#[tauri::command]
fn creance_up() -> i32 {
    // Keep the desktop shell on the exact CLI orchestration path: lifecycle
    // locking, egress proof, seal/reboot and gate startup are not optional
    // backend details.
    creance::cmds::cmd_up()
}

#[tauri::command]
fn creance_stop() -> i32 {
    let profile = profile();
    let instance =
        creance_vm::vm::instance_name(&profile, &creance_vm::vm::environment_dir(&profile));
    creance_vm::vm::stop_vm(&profile, &instance)
}

#[tauri::command]
fn proxy_start() -> i32 {
    let profile = profile();
    match creance_proxy::start_managed(&profile, &creance_vm::config::config_path()) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("creance: {e}");
            1
        }
    }
}

fn main() {
    // The same executable may be used as an ssh ProxyCommand helper when
    // ssh-over-vsock is explicitly enabled. Handle that before touching the
    // desktop environment or starting any Tauri machinery.
    let args: Vec<String> = std::env::args().collect();
    // The proxy supervisor launches a copy of this executable as its relay.
    // Dispatch before the desktop single-instance lock or window setup.
    if args.get(1).map(String::as_str) == Some("log-relay") {
        if args.len() != 3 || args[2] != "proxy" {
            eprintln!("usage: log-relay proxy");
            std::process::exit(2);
        }
        std::process::exit(creance_proxy::service::log_relay_proxy(&profile()));
    }
    if args.get(1).map(String::as_str) == Some("control-stdio") {
        let parsed = match (args.get(2), args.get(3)) {
            (Some(cid), Some(port)) => match (cid.parse::<u32>(), port.parse::<u32>()) {
                (Ok(cid), Ok(port)) => creance_vm::vsockctl::stdio_bridge(cid, port),
                _ => Err("control-stdio requires numeric cid and port".to_owned()),
            },
            _ => Err("usage: control-stdio <cid> <port>".to_owned()),
        };
        if let Err(e) = parsed {
            eprintln!("creance: {e}");
            std::process::exit(1);
        }
        return;
    }
    // Finder-launched apps inherit a minimal PATH; resolve Homebrew tools
    // (limactl et al) the way a terminal would. Unsafe env mutation is sound
    // here: it happens before any thread is started.
    #[allow(unsafe_code)]
    {
        let mut paths = std::env::var("PATH").unwrap_or_default();
        for p in ["/opt/homebrew/bin", "/usr/local/bin", "/opt/homebrew/sbin"] {
            if !paths.split(':').any(|x| x == p) {
                paths = format!("{p}:{paths}");
            }
        }
        unsafe { std::env::set_var("PATH", &paths) };
    }
    let profile = profile();
    let config_path = creance_vm::config::config_path();
    // D5 single instance: hold an exclusive lock in the profile for the
    // process lifetime. A second launch exits instead of starting another
    // serve/VM control plane. (The Tauri plugin needs a registry fetch that
    // this sandbox blocks; a std file lock is equivalent for dogfood.)
    let lock_path = std::path::Path::new(&config_path)
        .parent()
        .map(|p| p.join("app.lock"))
        .unwrap_or_else(|| std::path::PathBuf::from("app.lock"));
    let _instance_lock = match std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .open(&lock_path)
    {
        Ok(file) => match file.try_lock() {
            Ok(()) => Some(file),
            Err(_) => {
                eprintln!("creance is already running");
                return;
            }
        },
        Err(_) => None,
    };

    // 进程内起 workbench（端口=系统分配的空闲口），窗口再指过去。
    let listener = TcpListener::bind(("127.0.0.1", 0)).expect("bind loopback");
    let port = listener.local_addr().unwrap().port();
    drop(listener); // serve 重新绑定同一端口

    // D3/dev: a WKWebView window can point at the Vite design server so the
    // design gate is reviewed in the shipping renderer. Production keeps the
    // embedded serve URL.
    // D5: the serve root decides between first-run (next shell) and the
    // legacy workbench from the profile state.
    let web_url =
        std::env::var("CREANCE_WEB_URL").unwrap_or_else(|_| format!("http://127.0.0.1:{port}"));
    {
        let (profile, config_path) = (profile.clone(), config_path.clone());
        std::thread::spawn(move || {
            if let Err(e) = creance::serve::serve(&profile, &config_path, port) {
                eprintln!("creance serve stopped: {e}");
            }
        });
    }

    // The window must not navigate before the serve listener accepts; the
    // earlier "blank WKWebView" was this race, not the page.
    wait_for_serve(port);

    tauri::Builder::default()
        .setup(move |app| {
            let url: tauri::Url = web_url.parse().unwrap();
            eprintln!("creance window url: {url}");
            let builder = WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("creance")
                .inner_size(1280.0, 800.0)
                .min_inner_size(1024.0, 680.0);
            // Overlay/hidden-title are macOS-only builder methods in tao;
            // Linux keeps the native title bar.
            #[cfg(target_os = "macos")]
            let builder = builder
                .title_bar_style(tauri::TitleBarStyle::Overlay)
                .hidden_title(true);
            let window = builder.build()?;

            // Dev-only dogfood aid: TCC blocks synthetic clicks, so when
            // explicitly asked, drive the first-run button from inside the
            // webview itself (still the real UI path).
            if std::env::var("CREANCE_AUTOCLICK").is_ok() {
                let w = window.clone();
                std::thread::spawn(move || {
                    for _ in 0..14 {
                        std::thread::sleep(Duration::from_secs(5));
                        let _ = w.eval("document.querySelector('.fr__btn--primary')?.click()");
                    }
                });
            }

            // 关窗≠退出：workbench 收到后台托盘，与菜单栏工具的惯例一致。
            let w = window.clone();
            window.on_window_event(move |event| {
                if let tauri::WindowEvent::CloseRequested { api, .. } = event {
                    api.prevent_close();
                    let _ = w.hide();
                }
            });

            // 托盘菜单：窗口/核心生命周期/退出——不只一个被动图标。
            let show = MenuItem::with_id(app, "show", "显示窗口", true, None::<&str>)?;
            let start = MenuItem::with_id(app, "start", "启动核心", true, None::<&str>)?;
            let stop = MenuItem::with_id(app, "stop", "停止核心", true, None::<&str>)?;
            let quit = MenuItem::with_id(app, "quit", "退出 creance", true, None::<&str>)?;
            let menu = Menu::with_items(app, &[&show, &start, &stop, &quit])?;

            let tray = TrayIconBuilder::new()
                .icon(app.default_window_icon().unwrap().clone())
                .menu(&menu)
                .tooltip("creance — 巡检中")
                .on_menu_event(|app, event| match event.id().as_ref() {
                    "show" => {
                        if let Some(w) = app.get_webview_window("main") {
                            let _ = w.show();
                            let _ = w.set_focus();
                        }
                    }
                    "start" => start_core(),
                    "stop" => stop_core(),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            // 托盘巡检：每 5s 采一次 /api/status。
            std::thread::spawn(move || loop {
                let tip = match status_get(port) {
                    Some(v) => {
                        let core = v["core_running"].as_bool().unwrap_or(false);
                        let nodes = v["nodes"].as_u64().unwrap_or(0);
                        format!(
                            "creance — 核心{} · 节点 {} · {}",
                            if core { "运行" } else { "停止" },
                            nodes,
                            v["instance"].as_str().unwrap_or("?")
                        )
                    }
                    None => "creance — serve 不可达".to_owned(),
                };
                let _ = tray.set_tooltip(Some(&tip));
                std::thread::sleep(Duration::from_secs(5));
            });
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            creance_up,
            creance_stop,
            proxy_start
        ])
        .run(tauri::generate_context!())
        .expect("error while running creance desktop");
}

fn wait_for_serve(port: u16) {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    for _ in 0..200 {
        if TcpStream::connect_timeout(&addr, Duration::from_millis(100)).is_ok() {
            return;
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    eprintln!("creance serve did not bind on {port}");
}
