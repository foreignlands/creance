//! creance desktop shell — a thin Tauri window over `creance::serve`.
//!
//! 壳不重新发明 UI：进程内起 workbench 的 127.0.0.1 服务，窗口指过去；
//! 托盘轮询 /api/status，环境启停与 CLI 和内嵌服务共享生命周期操作。

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod lifecycle;

use creance::api::StatusResponse;
use creance::cmds::profile;
use creance::lifecycle::{Environment, Operation};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

use tauri::menu::{Menu, MenuItem};
use tauri::tray::TrayIconBuilder;
use tauri::{Manager, WebviewUrl, WebviewWindowBuilder};

fn status_get(port: u16) -> Option<StatusResponse> {
    let mut s = TcpStream::connect(("127.0.0.1", port)).ok()?;
    s.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
    s.write_all(b"GET /api/status HTTP/1.0\r\n\r\n").ok()?;
    let mut buf = Vec::new();
    s.read_to_end(&mut buf).ok()?;
    let text = String::from_utf8_lossy(&buf);
    let body = text.split("\r\n\r\n").nth(1)?;
    serde_json::from_str(body).ok()
}

fn start_core(environment: &Environment) -> i32 {
    lifecycle::exit_code(environment.execute(Operation::ProxyStart))
}

// The tray stops networking only. It must leave the running VM alone.
fn stop_core(environment: &Environment) {
    lifecycle::exit_code(environment.execute(Operation::ProxyStop));
}

#[tauri::command]
fn creance_up(environment: tauri::State<'_, Environment>) -> i32 {
    lifecycle::up(|operation| environment.execute(operation))
}

#[tauri::command]
fn creance_stop(environment: tauri::State<'_, Environment>) -> i32 {
    lifecycle::stop(|operation| environment.execute(operation))
}

#[tauri::command]
fn proxy_start(environment: tauri::State<'_, Environment>) -> i32 {
    start_core(environment.inner())
}

fn main() {
    // Supervisors and ssh may re-exec this binary. Dispatch their commands
    // before touching the desktop environment or starting any Tauri machinery.
    let args: Vec<String> = std::env::args().collect();
    if let Some(code) = lifecycle::gate_daemon(&args, creance_gate::gate::run_daemon) {
        std::process::exit(code);
    }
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
    let environment = Environment::current();
    let _instance_lock = match environment.desktop_lock() {
        Ok(lock) => lock,
        Err(e) => std::process::exit(lifecycle::exit_code(Err(e))),
    };
    let server = match creance::serve::Workbench::bind(environment.clone(), 0) {
        Ok(server) => server,
        Err(e) => {
            eprintln!("creance: {e}");
            std::process::exit(1);
        }
    };
    let port = server.port();
    let web_url = format!("http://127.0.0.1:{port}");
    // A local Vite override is a development-only feature.
    #[cfg(debug_assertions)]
    let web_url = std::env::var("CREANCE_WEB_URL").unwrap_or(web_url);
    std::thread::spawn(move || {
        if let Err(e) = server.run() {
            eprintln!("creance serve stopped: {e}");
        }
    });

    tauri::Builder::default()
        .manage(environment)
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
                    "start" => {
                        start_core(app.state::<Environment>().inner());
                    }
                    "stop" => stop_core(app.state::<Environment>().inner()),
                    "quit" => app.exit(0),
                    _ => {}
                })
                .build(app)?;
            // 托盘巡检：每 5s 采一次 /api/status。
            std::thread::spawn(move || loop {
                let tip = match status_get(port) {
                    Some(status) => lifecycle::tray_tip(
                        status.core_state,
                        status.store_state,
                        status.nodes,
                        &status.instance,
                    ),
                    None => "creance — 暂无法读取状态".to_owned(),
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
