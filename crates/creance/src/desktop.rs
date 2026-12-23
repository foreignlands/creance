//! 桌面串流桥（STRICT-REVIEW-2026-11-29-D3 §5.3 第二层）。
//!
//! 旧链路：浏览器 → ssh -L 转发 → guest websockify（Python）↔ Xvnc，
//! noVNC 页面资产也由 guest 提供。问题：guest 侧 Python 面、宿主侧
//! 额外监听端口、guest 页面与宿主页面同源混滑（loopback CSRF 门形同
//! 虚设——这正是令牌层存在的理由之一）。
//!
//! 新链路：noVNC 资产宿主内嵌（vite 产物 desktop.html），浏览器
//! WebSocket 打到 serve 的 /api/desktop-ws，本模块完成 WS 帧 ↔ 裸 TCP
//! 字节流的桥接；TCP 侧不监听任何端口——ssh -W 把 guest 127.0.0.1:5900
//! 的 Xvnc 直接 multiplex 到子进程标准输入输出上。

use crate::ws::{self, Frame};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::process::{Command, Stdio};

// The OAuth CLI and workbench share a single guest X session. Confirm the
// requested state on the same SSH channel before acknowledging a transition.
fn confirm_state(status: Result<String, String>, expected: &str) -> Result<(), String> {
    let status = status.map_err(|_| "无法确认来宾桌面状态，请检查连接和桌面组件".to_owned())?;
    if status.trim() != expected {
        return Err("来宾桌面状态与请求不符，请检查桌面后再操作".to_owned());
    }
    Ok(())
}

pub(crate) fn open_session(profile: &str, instance: &str) -> Result<(), String> {
    let status = creance_vm::vm::guest_script_ok_within(
        profile,
        instance,
        "sh /usr/local/bin/creance-oauth start >/dev/null && sh /usr/local/bin/creance-oauth status",
        creance_vm::vm::GUEST_SCRIPT_BUDGET,
    );
    confirm_state(status, "up")
}

pub(crate) fn close_session(profile: &str, instance: &str) -> Result<(), String> {
    // Give Xvnc time to handle the shutdown signal.
    let status = creance_vm::vm::guest_script_ok_within(
        profile,
        instance,
        "sh /usr/local/bin/creance-oauth stop >/dev/null && sleep 1 && sh /usr/local/bin/creance-oauth status",
        creance_vm::vm::GUEST_SCRIPT_BUDGET,
    );
    confirm_state(status, "down")
}

fn pump_frames(mut socket: TcpStream, mut guest: impl Read) {
    let mut buf = [0u8; 16384];
    loop {
        match guest.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if ws::write_frame(&mut socket, 0x2, &buf[..n]).is_err() {
                    break;
                }
            }
        }
    }
    // A cloned socket alone keeps both peers waiting after SSH EOF.
    let _ = socket.shutdown(std::net::Shutdown::Both);
}

/// 在已升级的连接上跑桌面桥。阻塞至任一侧关闭。
pub fn run_bridge(mut stream: TcpStream, key: &str, profile: &str) -> Result<(), String> {
    let _ = stream.set_read_timeout(None);
    let accept = ws::accept_key(key);
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream
        .write_all(resp.as_bytes())
        .map_err(|e| e.to_string())?;

    let instance = crate::serve::running_instance(profile)?;
    let target = creance_vm::vm::ssh_target(profile, &instance)?;
    let mut cmd = Command::new("ssh");
    creance_vm::vm::apply_ssh_options(&mut cmd, &target)?;
    cmd.arg("-o")
        .arg("StrictHostKeyChecking=yes")
        // -W：把 guest loopback 的 Xvnc 端口 multiplex 到 stdio——无 -L
        // 监听端口、无 pty、无远端命令，字节流即 RFB。
        .arg("-W")
        .arg("127.0.0.1:5900")
        .arg("127.0.0.1");
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let writer = stream.try_clone().map_err(|e| e.to_string())?;
    let mut child = cmd.spawn().map_err(|e| format!("ssh 隧道失败：{e}"))?;
    let child_stdout = child.stdout.take().expect("piped");
    let mut child_stdin = child.stdin.take().expect("piped");

    let pump = std::thread::spawn(move || pump_frames(writer, child_stdout));
    while let Some(frame) = ws::read_frame(&mut stream) {
        match frame {
            Frame::Binary(data) | Frame::Text(data) => {
                if child_stdin.write_all(&data).is_err() {
                    break;
                }
            }
            Frame::Ping(p) => {
                if ws::write_frame(&mut stream, 0xA, &p).is_err() {
                    break;
                }
            }
            Frame::Close => break,
            Frame::Pong(_) => {}
        }
    }
    // 终了纪律与 term 相同：browser 断开=ssh 必死
    let _ = stream.shutdown(std::net::Shutdown::Both);
    let _ = child.kill();
    let _ = child.wait();
    let _ = pump.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_status_must_match_the_requested_state_exactly() {
        assert!(confirm_state(Ok("up\n".into()), "up").is_ok());
        assert!(confirm_state(Ok("down\n".into()), "down").is_ok());
        for stale in ["", "not up", "up\ndown", "down"] {
            assert!(confirm_state(Ok(stale.into()), "up").is_err());
        }
        assert!(confirm_state(Err("unavailable".into()), "down").is_err());
    }

    #[test]
    fn desktop_guest_eof_wakes_the_browser_reader_after_the_final_frame() {
        use std::time::Duration;
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let mut browser = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (mut reader, _) = listener.accept().unwrap();
        for stream in [&reader, &browser] {
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
        }
        let writer = reader.try_clone().unwrap();
        let pump = std::thread::spawn(move || pump_frames(writer, &b"frame"[..]));
        let mut bytes = Vec::new();
        browser.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, b"\x82\x05frame");
        assert_eq!(reader.read(&mut [0_u8; 1]).unwrap(), 0);
        pump.join().unwrap();
    }
}
