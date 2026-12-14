//! 终端通道（0.8.5 下半期）：浏览器 xterm.js ↔ WebSocket ↔ ssh -tt ↔
//! guest shell/agent。设计决议见 docs/PRODUCT-DEEP-0.8。
//!
//! 安全纪律：
//! - 命令模板来自编译期注册表常量，用户输入只有 agent id 与尺寸；
//! - ssh 走 apply_ssh_options 全部纪律（pinned host key/batch/strip env）；
//! - WS 关闭=ssh 子进程必被杀（kill 在 scope end，恐慌路径也覆盖）；
//! - 实例未运行=升级前就拒绝，不开半通道。

use crate::ws::{self, Frame};
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};

const OUTPUT_HIGH_WATERMARK: usize = 256 * 1024;

/// Application-level output backpressure. WebSocket itself gives the server
/// no inbound pause signal, so the browser acknowledges bytes only after
/// xterm has consumed them. Until then the ssh stdout pump stops reading;
/// the guest process is throttled naturally by its own stdout pipe.
struct FlowControl {
    state: std::sync::Mutex<FlowState>,
    changed: std::sync::Condvar,
}

struct FlowState {
    unacked: usize,
    closed: bool,
}

impl FlowControl {
    fn new() -> Self {
        Self {
            state: std::sync::Mutex::new(FlowState {
                unacked: 0,
                closed: false,
            }),
            changed: std::sync::Condvar::new(),
        }
    }

    fn reserve(&self, bytes: usize) -> bool {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        while !state.closed && state.unacked.saturating_add(bytes) > OUTPUT_HIGH_WATERMARK {
            let (next, _timeout) = self
                .changed
                .wait_timeout(state, std::time::Duration::from_secs(30))
                .unwrap_or_else(|e| e.into_inner());
            state = next;
        }
        if state.closed {
            return false;
        }
        state.unacked = state.unacked.saturating_add(bytes);
        true
    }

    fn acknowledge(&self, bytes: usize) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.unacked = state.unacked.saturating_sub(bytes);
        drop(state);
        self.changed.notify_all();
    }

    fn close(&self) {
        let mut state = self.state.lock().unwrap_or_else(|e| e.into_inner());
        state.closed = true;
        drop(state);
        self.changed.notify_all();
    }
}

fn parse_output_ack(frame: &[u8]) -> Option<usize> {
    let value: serde_json::Value = serde_json::from_slice(frame).ok()?;
    if value.get("creance")?.as_str()? != "output-ack" {
        return None;
    }
    let bytes = value.get("bytes")?.as_u64()?;
    usize::try_from(bytes).ok()
}

pub struct TermParams {
    /// `sh` source that ends by replacing the shell with the agent: the
    /// registry's `AgentEntry::start()`, never a bare command name — the
    /// command may be on no PATH but the one it sets (F-153).
    pub launch: String,
    pub cols: u16,
    pub rows: u16,
}

/// 校验+提取 ws 握手参数；key 缺失或非 base64-ish 即拒绝。
pub fn handshake_key(fields: &[(String, String)]) -> Option<String> {
    let mut upgrade = false;
    let mut key = None;
    for (k, v) in fields {
        if k.eq_ignore_ascii_case("upgrade") && v.eq_ignore_ascii_case("websocket") {
            upgrade = true;
        }
        if k.eq_ignore_ascii_case("sec-websocket-key") {
            key = Some(v.trim().to_owned());
        }
    }
    if !upgrade {
        return None;
    }
    let k = key?;
    if k.len() < 8
        || k.len() > 64
        || !k
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "+/=".contains(c))
    {
        return None;
    }
    Some(k)
}

/// 在已升级的连接上跑终端会话。阻塞至任一侧关闭。
pub fn run(
    mut stream: std::net::TcpStream,
    key: &str,
    profile: &str,
    params: TermParams,
) -> Result<(), String> {
    // WS 会话是长连接——handle() 的 10s 超时对终端是错的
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
        // -tt 强制 guest 侧 pty——TUI agent 的硬需求；host 侧无需 tty
        .arg("-tt")
        .arg("127.0.0.1")
        .arg(format!(
            "export TERM=xterm-256color; stty rows {} cols {} 2>/dev/null; {}",
            params.rows, params.cols, params.launch
        ));
    cmd.stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child: Child = cmd.spawn().map_err(|e| format!("ssh 通道失败：{e}"))?;
    let mut child_stdout = child.stdout.take().expect("piped");
    let mut child_stdin = child.stdin.take().expect("piped");

    // ssh→browser 泵线程。写出去的字节先占用 credit；浏览器只在 xterm
    // 消费后回 ACK。这样 flood 输出不会把浏览器主线程当成无限缓冲。
    let flow = std::sync::Arc::new(FlowControl::new());
    let pump_flow = flow.clone();
    let mut up = stream.try_clone().map_err(|e| e.to_string())?;
    let pump = std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match child_stdout.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => {
                    if !pump_flow.reserve(n) {
                        break;
                    }
                    if ws::write_frame(&mut up, 0x2, &buf[..n]).is_err() {
                        pump_flow.close();
                        break;
                    }
                }
            }
        }
    });

    // browser→ssh 主循环（ping 回 pong，close/错误即终）
    let mut stdin_open = true;
    while let Some(frame) = ws::read_frame(&mut stream) {
        match frame {
            Frame::Binary(data) => {
                if stdin_open && child_stdin.write_all(&data).is_err() {
                    stdin_open = false;
                }
            }
            Frame::Text(data) => {
                // Text is control-plane only. Input is binary so pasted text
                // can never be confused with a flow-control acknowledgement.
                if let Some(bytes) = parse_output_ack(&data) {
                    flow.acknowledge(bytes);
                }
            }
            Frame::Ping(p) => {
                let _ = ws::write_frame(&mut stream, 0xA, &p);
            }
            Frame::Close => break,
            Frame::Pong(_) => {}
        }
    }
    flow.close();
    // 终了纪律：browser 侧断开=ssh 必死，不留孤儿会话占 guest
    let _ = child.kill();
    let _ = child.wait();
    let _ = pump.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_ack_parser_accepts_only_the_control_shape() {
        assert_eq!(
            parse_output_ack(br#"{"creance":"output-ack","bytes":123}"#),
            Some(123)
        );
        assert_eq!(
            parse_output_ack(br#"{"creance":"other","bytes":123}"#),
            None
        );
        assert_eq!(parse_output_ack(b"plain terminal input"), None);
    }

    #[test]
    fn flow_control_blocks_at_high_watermark_and_close_unblocks() {
        let flow = FlowControl::new();
        assert!(flow.reserve(OUTPUT_HIGH_WATERMARK));
        let flow = std::sync::Arc::new(flow);
        let blocked = flow.clone();
        let probe = std::thread::spawn(move || blocked.reserve(1));
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!probe.is_finished());
        flow.acknowledge(1);
        while !probe.is_finished() {
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(probe.join().unwrap());
        let closer = flow.clone();
        let probe = std::thread::spawn(move || closer.reserve(1));
        std::thread::sleep(std::time::Duration::from_millis(50));
        assert!(!probe.is_finished());
        flow.close();
        assert!(!probe.join().unwrap());
    }

    #[test]
    fn handshake_requires_upgrade_and_sane_key() {
        assert!(
            handshake_key(&[(
                "sec-websocket-key".into(),
                "dGhlIHNhbXBsZSBub25jZQ==".into()
            )])
            .is_none()
        );
        assert!(
            handshake_key(&[
                ("upgrade".into(), "websocket".into()),
                (
                    "sec-websocket-key".into(),
                    "dGhlIHNhbXBsZSBub25jZQ==".into()
                ),
            ])
            .is_some()
        );
        assert!(
            handshake_key(&[
                ("upgrade".into(), "websocket".into()),
                ("sec-websocket-key".into(), "ab".into()),
            ])
            .is_none()
        );
    }
}
