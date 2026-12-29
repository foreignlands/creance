//! Only compiled on platforms with tray tooltip support.
mod text;

use creance::api::StatusResponse;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::time::Duration;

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

pub(crate) fn start(tray: tauri::tray::TrayIcon, port: u16) {
    let _ = tray.set_tooltip(Some("creance — 巡检中"));
    std::thread::spawn(move || loop {
        let tip = match status_get(port) {
            Some(status) => text::tray_tip(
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
}
