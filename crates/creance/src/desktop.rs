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

/// 在已升级的连接上跑桌面桥。阻塞至任一侧关闭。
pub fn run_bridge(mut stream: TcpStream, key: &str, profile: &str) -> Result<(), String> {
    let _ = stream.set_read_timeout(None);
    let accept = ws::accept_key(key);
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\nSec-WebSocket-Protocol: binary\r\n\r\n"
    );
    stream
        .write_all(resp.as_bytes())
        .map_err(|e| e.to_string())?;

    let instance = crate::serve::running_instance(profile)?;
    let target = creance_vm::vm::ssh_target(profile, &instance)?;
    let mut cmd = Command::new("ssh");
    creance_vm::vm::apply_ssh_options(&mut cmd, &target);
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
    let mut child = cmd.spawn().map_err(|e| format!("ssh 隧道失败：{e}"))?;
    let mut child_stdout = child.stdout.take().expect("piped");
    let mut child_stdin = child.stdin.take().expect("piped");

    // guest→browser 泵：RFB 字节流包成 binary WS 帧
    let mut up = stream.try_clone().map_err(|e| e.to_string())?;
    let pump = std::thread::spawn(move || {
        let mut buf = [0u8; 16384];
        loop {
            match child_stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if ws::write_frame(&mut up, 0x2, &buf[..n]).is_err() {
                        break;
                    }
                }
            }
        }
    });

    // browser→guest 主循环
    let mut stdin_open = true;
    while let Some(frame) = ws::read_frame(&mut stream) {
        match frame {
            Frame::Binary(data) | Frame::Text(data) => {
                if stdin_open && child_stdin.write_all(&data).is_err() {
                    stdin_open = false;
                }
            }
            Frame::Ping(p) => {
                let _ = ws::write_frame(&mut stream, 0xA, &p);
            }
            Frame::Close => break,
            Frame::Pong(_) => {}
        }
    }
    // 终了纪律与 term 相同：browser 断开=ssh 必死
    let _ = child.kill();
    let _ = child.wait();
    let _ = pump.join();
    Ok(())
}
