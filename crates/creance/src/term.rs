//! 终端通道（0.8.5 下半期）：浏览器 xterm.js ↔ WebSocket ↔ ssh -tt ↔
//! guest shell/agent。设计决议见 docs/PRODUCT-DEEP-0.8。
//!
//! 安全纪律：
//! - 命令模板来自编译期注册表常量，用户输入只有 agent id 与尺寸；
//! - ssh 走 apply_ssh_options 全部纪律（pinned host key/batch/strip env）；
//! - WS 关闭=ssh 子进程必被杀：会话拿着的是 `KillOnDrop`，正常结束、提前返回、恐慌
//!   退栈都经过它的 Drop（杀掉并收尸），不靠调用处记得；
//! - 实例未运行=升级前就拒绝，不开半通道。
//!
//! 控制面只走 Text 帧（输入永远是 Binary 帧，粘贴的文字冒充不了控制帧）：
//! - `{"creance":"output-ack","bytes":N}`：浏览器确认已经消费了 N 字节的输出；
//! - `{"creance":"resize","cols":C,"rows":R}`：终端窗口的新尺寸。ssh 只在本地有
//!   终端的时候才把尺寸转告客体，所以它跑在宿主侧的一个伪终端上
//!   （`creance_vm::pty`）。

use crate::ws::{self, Frame};
use creance_vm::pty::Pty;
use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::sync::Arc;

const OUTPUT_HIGH_WATERMARK: usize = 256 * 1024;

/// 终端窗口的尺寸：握手里给的，和 resize 帧里给的，用的是同一组上下限。
pub const DEFAULT_COLS: u16 = 80;
pub const MAX_COLS: u16 = 500;
pub const DEFAULT_ROWS: u16 = 24;
pub const MAX_ROWS: u16 = 200;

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

/// The process on the pseudo-terminal, for as long as the session has it.
/// However the session lets go of it — its end, an early return, a panic
/// unwinding through — the process is killed and waited for. A `Child` that
/// is only dropped keeps running.
struct KillOnDrop(Option<Child>);

impl KillOnDrop {
    /// The process's pid, to tell it the window changed.
    fn id(&self) -> u32 {
        self.0.as_ref().map_or(0, Child::id)
    }

    /// Ends the process now; letting go afterwards does nothing more.
    fn end(&mut self) {
        if let Some(mut child) = self.0.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

impl Drop for KillOnDrop {
    fn drop(&mut self) {
        self.end();
    }
}

/// Closes the flow when the session lets go of it, however it goes: the pump
/// thread waits on the flow, and one that unwound out of a panic would never
/// close it.
struct CloseOnDrop(Arc<FlowControl>);

impl Drop for CloseOnDrop {
    fn drop(&mut self) {
        self.0.close();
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

/// `{"creance":"resize","cols":C,"rows":R}`，尺寸在握手的上下限之内。
fn parse_resize(frame: &[u8]) -> Option<(u16, u16)> {
    let value: serde_json::Value = serde_json::from_slice(frame).ok()?;
    if value.get("creance")?.as_str()? != "resize" {
        return None;
    }
    let cols = u16::try_from(value.get("cols")?.as_u64()?).ok()?;
    let rows = u16::try_from(value.get("rows")?.as_u64()?).ok()?;
    ((1..=MAX_COLS).contains(&cols) && (1..=MAX_ROWS).contains(&rows)).then_some((cols, rows))
}

pub struct TermParams {
    /// `sh` source that ends by replacing the shell with the agent: the
    /// registry's `AgentEntry::start()`, never a bare command name — the
    /// command may be on no PATH but the one it sets (F-153).
    pub launch: String,
    pub cols: u16,
    pub rows: u16,
}

fn guest_command(params: &TermParams) -> String {
    format!(
        "{}export TERM=xterm-256color; stty rows {} cols {} 2>/dev/null; {}",
        creance_vm::provision::SESSION_UTF8,
        params.rows,
        params.cols,
        params.launch
    )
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
        .arg(guest_command(&params));
    cmd.stderr(Stdio::null());
    // ssh 把本地终端的设置原样带给客体的伪终端，也只在本地有终端时转告窗口
    // 尺寸：它的标准输入和输出是宿主侧伪终端的从端。
    let pty =
        Pty::open(params.cols, params.rows).map_err(|e| format!("终端的伪终端开不出来：{e}"))?;
    let ssh = KillOnDrop(Some(
        pty.spawn(cmd).map_err(|e| format!("ssh 通道失败：{e}"))?,
    ));
    session(stream, pty, ssh)
}

/// 升级之后的一切：ssh（测试里是替身）在伪终端上，浏览器在流上。阻塞到
/// 任一侧关闭。
fn session(
    mut stream: std::net::TcpStream,
    mut pty: Pty,
    mut ssh: KillOnDrop,
) -> Result<(), String> {
    // 浏览器侧断开=ssh 必死，不留孤儿会话占 guest：开不出两边的句柄时也一样。
    // ssh 自始至终在 KillOnDrop 里，这条函数怎么出去它都会被杀。
    let mut up = match stream.try_clone() {
        Ok(up) => up,
        Err(e) => {
            ssh.end();
            return Err(e.to_string());
        }
    };
    let mut reader = match pty.try_clone() {
        Ok(reader) => reader,
        Err(e) => {
            ssh.end();
            return Err(format!("终端的伪终端读不了：{e}"));
        }
    };

    // ssh→browser 泵线程。写出去的字节先占用 credit；浏览器只在 xterm
    // 消费后回 ACK。这样 flood 输出不会把浏览器主线程当成无限缓冲。
    let flow = CloseOnDrop(Arc::new(FlowControl::new()));
    let pump_flow = Arc::clone(&flow.0);
    let pump = std::thread::spawn(move || {
        let mut buf = [0u8; 8192];
        loop {
            match reader.read(&mut buf) {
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
                if stdin_open && pty.write_all(&data).is_err() {
                    stdin_open = false;
                }
            }
            Frame::Text(data) => {
                control(&mut pty, ssh.id(), &flow.0, &data);
            }
            Frame::Ping(p) => {
                let _ = ws::write_frame(&mut stream, 0xA, &p);
            }
            Frame::Close => break,
            Frame::Pong(_) => {}
        }
    }
    // 终了纪律：browser 侧断开=ssh 必死，不留孤儿会话占 guest。先放泵线程
    // 走，再收 ssh；泵线程可能正等着流量余额，不先关它就不结束。
    flow.0.close();
    ssh.end();
    let _ = pump.join();
    Ok(())
}

/// Text 帧只走控制面：字节的确认，或者窗口的新尺寸。输入是 Binary 帧，
/// 粘贴的文字永远冒充不了流量控制的确认。
fn control(pty: &mut Pty, ssh: u32, flow: &FlowControl, frame: &[u8]) {
    if let Some(bytes) = parse_output_ack(frame) {
        flow.acknowledge(bytes);
    } else if let Some((cols, rows)) = parse_resize(frame) {
        // 先改尺寸、后发信号：ssh 收到信号时读到的就是新尺寸。尺寸改不成
        // 就不发信号。ssh 还没连上时信号被丢掉（SIGWINCH 默认就是忽略），
        // 不要紧：它建会话时读到的是伪终端上最新的尺寸。拖动窗口时帧挨得
        // 很近：伪终端把挨得近的并成最后一帧，间隔之后落上去（F-185）。
        let _ = pty.resize(cols, rows, ssh);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;
    use std::time::{Duration, Instant};

    #[cfg(target_os = "linux")]
    #[test]
    fn guest_terminal_preserves_utf8_and_repairs_unusable_locales() {
        let cmd = guest_command(&TermParams {
            launch: r#"printf '%s ' "$LC_ALL"; /usr/bin/locale charmap"#.into(),
            cols: 80,
            rows: 24,
        });
        for (locale, expected) in [
            ("C", "C.UTF-8"),
            ("C.utf8", "C.utf8"),
            ("invalid.UTF-8", "C.UTF-8"),
        ] {
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", &cmd])
                .env_clear()
                .env("LC_ALL", locale)
                .stdin(std::process::Stdio::null())
                .output()
                .unwrap();
            assert!(out.status.success());
            assert_eq!(out.stdout, format!("{expected} UTF-8\n").as_bytes());
        }
    }

    /// A process standing in for ssh: it says when it is up, and says so
    /// again when it is told the window changed.
    const STAND_IN: &str =
        r#"trap "echo WINDOW-CHANGED" WINCH; echo ready; while :; do sleep 0.2; done"#;

    fn stand_in() -> (Pty, KillOnDrop) {
        let pty = Pty::open(80, 24).expect("the pseudo-terminal was not opened");
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", STAND_IN]).stderr(Stdio::null());
        let child = pty.spawn(cmd).expect("the stand-in was not started");
        (pty, KillOnDrop(Some(child)))
    }

    /// Reads the pseudo-terminal until `want` shows up and gives back
    /// everything read. Ten seconds without it fails the test.
    fn read_until(pty: &Pty, want: &[u8]) -> Vec<u8> {
        let mut reader = pty.try_clone().expect("a second handle on the master");
        let want = want.to_vec();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut got = Vec::new();
            let mut buf = [0u8; 512];
            while !got.windows(want.len()).any(|w| w == want) {
                match reader.read(&mut buf) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => got.extend_from_slice(&buf[..n]),
                }
            }
            let _ = tx.send(got);
        });
        rx.recv_timeout(Duration::from_secs(10))
            .expect("nothing came from the stand-in within ten seconds")
    }

    /// One frame as a browser sends it: masked.
    fn client_frame(opcode: u8, payload: &[u8]) -> Vec<u8> {
        assert!(payload.len() < 126, "the helper writes short frames only");
        let mut frame = vec![0x80 | opcode, 0x80 | payload.len() as u8];
        let mask = [1, 2, 3, 4];
        frame.extend_from_slice(&mask);
        frame.extend(payload.iter().enumerate().map(|(i, b)| b ^ mask[i % 4]));
        frame
    }

    /// One frame from the server: its opcode and what it carries.
    fn server_frame(stream: &mut TcpStream) -> Option<(u8, Vec<u8>)> {
        let mut head = [0u8; 2];
        stream.read_exact(&mut head).ok()?;
        let mut len = u64::from(head[1] & 0x7f);
        if len == 126 {
            let mut b = [0u8; 2];
            stream.read_exact(&mut b).ok()?;
            len = u64::from(u16::from_be_bytes(b));
        }
        let mut payload = vec![0u8; usize::try_from(len).ok()?];
        stream.read_exact(&mut payload).ok()?;
        Some((head[0] & 0x0f, payload))
    }

    /// What the stand-in wrote, read from the server's frames until `want`
    /// shows up. The socket's read timeout is what makes a missing word fail.
    fn served_until(stream: &mut TcpStream, want: &[u8]) -> Vec<u8> {
        let mut text = Vec::new();
        while !text.windows(want.len()).any(|w| w == want) {
            match server_frame(stream) {
                Some((0x2, payload)) => text.extend(payload),
                other => panic!("the server sent {other:?} before {want:?}: {text:?}"),
            }
        }
        text
    }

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
        // A resize is not an acknowledgement.
        assert_eq!(
            parse_output_ack(br#"{"creance":"resize","cols":80,"rows":24}"#),
            None
        );
    }

    #[test]
    fn a_resize_is_read_only_within_the_handshake_bounds() {
        assert_eq!(
            parse_resize(br#"{"creance":"resize","cols":132,"rows":43}"#),
            Some((132, 43))
        );
        assert_eq!(
            parse_resize(br#"{"creance":"resize","cols":500,"rows":200}"#),
            Some((500, 200))
        );
        for frame in [
            &br#"{"creance":"resize","cols":0,"rows":43}"#[..],
            &br#"{"creance":"resize","cols":501,"rows":43}"#[..],
            &br#"{"creance":"resize","cols":132,"rows":0}"#[..],
            &br#"{"creance":"resize","cols":132,"rows":201}"#[..],
            &br#"{"creance":"resize","cols":"132","rows":43}"#[..],
            &br#"{"creance":"resize","cols":132}"#[..],
            &br#"{"creance":"resize","cols":-1,"rows":43}"#[..],
            &br#"{"creance":"resize","cols":65536,"rows":43}"#[..],
            &br#"{"creance":"output-ack","bytes":132}"#[..],
            &br#"{"creance":"other","cols":132,"rows":43}"#[..],
            &br#"{"cols":132,"rows":43}"#[..],
            b"plain terminal input".as_slice(),
            b"",
        ] {
            assert_eq!(parse_resize(frame), None, "{frame:?}");
        }
    }

    #[test]
    fn a_resize_frame_sets_the_window_and_tells_ssh() {
        let (mut pty, child) = stand_in();
        let flow = FlowControl::new();
        read_until(&pty, b"ready");
        control(
            &mut pty,
            child.id(),
            &flow,
            br#"{"creance":"resize","cols":132,"rows":43}"#,
        );
        // The frame comes inside the interval after the start, so the
        // pseudo-terminal gives it on the next tick; the signal follows the
        // size, so once the word is here the size is too.
        assert!(
            read_until(&pty, b"WINDOW-CHANGED")
                .windows(14)
                .any(|w| w == b"WINDOW-CHANGED")
        );
        assert_eq!(pty.size().unwrap(), (132, 43));
    }

    #[test]
    fn a_resize_that_is_not_read_changes_nothing() {
        let (mut pty, child) = stand_in();
        let flow = FlowControl::new();
        read_until(&pty, b"ready");
        for frame in [
            &br#"{"creance":"resize","cols":0,"rows":43}"#[..],
            &br#"{"creance":"resize","cols":501,"rows":43}"#[..],
            &br#"{"creance":"output-ack","bytes":4}"#[..],
            b"plain terminal input".as_slice(),
            b"",
        ] {
            control(&mut pty, child.id(), &flow, frame);
        }
        assert_eq!(pty.size().unwrap(), (80, 24));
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

    /// The whole channel below the handshake, over a real socket: a resize
    /// frame from the browser reaches the process on the pseudo-terminal,
    /// its output reaches the browser, and a close frame ends everything.
    #[test]
    fn a_resize_frame_over_the_socket_reaches_the_process_and_the_session_ends() {
        let (pty, child) = stand_in();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let mut browser = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        browser
            .set_read_timeout(Some(Duration::from_secs(10)))
            .unwrap();
        let server = listener.accept().unwrap().0;
        let pid = i32::try_from(child.id()).unwrap();
        let session = std::thread::spawn(move || session(server, pty, child));
        // Wait for the stand-in's word before resizing: a signal that comes
        // before it listens for it is dropped.
        assert!(served_until(&mut browser, b"ready").ends_with(b"ready\r\n"));
        browser
            .write_all(&client_frame(
                0x1,
                br#"{"creance":"resize","cols":132,"rows":43}"#,
            ))
            .unwrap();
        assert!(
            served_until(&mut browser, b"WINDOW-CHANGED")
                .windows(14)
                .any(|w| w == b"WINDOW-CHANGED")
        );
        // What the browser types reaches the terminal: a line typed in is
        // echoed by the terminal itself (nobody on the other side reads it).
        browser
            .write_all(&client_frame(0x2, b"typed-in\n"))
            .unwrap();
        assert!(
            served_until(&mut browser, b"typed-in\r\n").ends_with(b"typed-in\r\n"),
            "what was typed did not come back"
        );
        // A close frame ends the session, and the session ends the process.
        browser.write_all(&client_frame(0x8, b"")).unwrap();
        drop(browser);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !session.is_finished() {
            assert!(Instant::now() < deadline, "the session did not end");
            std::thread::sleep(Duration::from_millis(10));
        }
        session.join().unwrap().unwrap();
        // Ended means gone: the session killed the process and waited for it.
        assert!(
            !creance_vm::pidfile::process_alive(pid),
            "the stand-in outlived the session"
        );
    }

    /// F-186: the promise in this module's head is the guard's, not a call
    /// the session has to remember. Letting go of the guard however — without
    /// `end` — kills the process and waits for it; `end` leaves nothing for
    /// the let-go to signal again.
    #[test]
    fn letting_go_of_the_process_kills_it_and_waits() {
        let (_pty, child) = stand_in();
        let pid = i32::try_from(child.id()).unwrap();
        read_until(&_pty, b"ready");
        assert!(creance_vm::pidfile::process_alive(pid));
        drop(child);
        assert!(
            !creance_vm::pidfile::process_alive(pid),
            "the stand-in outlived the guard"
        );

        let (_pty, mut ended) = stand_in();
        let pid = i32::try_from(ended.id()).unwrap();
        ended.end();
        assert!(ended.0.is_none(), "end left the process in the guard");
        assert!(!creance_vm::pidfile::process_alive(pid));
    }

    /// F-186: the session takes the guard by value, so every way out of it
    /// lets go of the process; and `run` wraps what it spawns in one before
    /// anything else can fail.
    #[test]
    fn the_session_holds_the_process_by_the_guard() {
        let source = include_str!("term.rs");
        let signature = source
            .split("fn session(")
            .nth(1)
            .and_then(|rest| rest.split(") -> Result<(), String> {").next())
            .expect("the session's signature");
        assert!(signature.contains("mut ssh: KillOnDrop,"), "{signature}");
        assert!(source.contains("session(stream, pty, ssh)"));
        assert!(source.contains("KillOnDrop(Some("));
        let wrapped = source
            .split("KillOnDrop(Some(")
            .nth(1)
            .and_then(|rest| rest.split(")).unwrap();").next())
            .and_then(|rest| rest.split('?').next())
            .expect("what run wraps");
        assert!(wrapped.contains("pty.spawn(cmd)"), "{wrapped}");
    }
}
