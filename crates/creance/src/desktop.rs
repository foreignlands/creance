use crate::ws::{self, Frame};
use std::io::{self, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex};

// The OAuth CLI and workbench share a single guest X session. Confirm the
// requested state on the same SSH channel before acknowledging a transition.
fn confirm_state(status: Result<String, String>, expected: &str) -> Result<(), String> {
    let status = status.map_err(|_| "无法确认来宾桌面状态，请检查连接和桌面组件".to_owned())?;
    if expected == "up" && status.trim() == "display-unavailable" {
        return Err("来宾缺少显示组件或编码器。终端仍可使用，请在应用页检查显示组件。".to_owned());
    }
    if status.trim() != expected {
        return Err("来宾桌面状态与请求不符，请检查桌面后再操作".to_owned());
    }
    Ok(())
}

pub(crate) enum Client {
    OAuth,
    Workbench { native: bool },
}

fn bridge_command() -> String {
    format!(
        "{}\nCREANCE_DISPLAY_SCROLL=1 exec \"$display_program\"",
        creance_vm::display::SELECT
    )
}

fn start_script(client: Client) -> String {
    let check = match client {
        Client::OAuth => String::new(),
        Client::Workbench { .. } => format!(
            "{}\nif ! \"$display_program\" --check >/dev/null 2>&1; then echo display-unavailable; exit 0; fi\n",
            creance_vm::display::SELECT
        ),
    };
    let arg = if matches!(client, Client::Workbench { native: true }) {
        " native"
    } else {
        ""
    };
    format!(
        "{check}sh /usr/local/bin/creance-oauth start{arg} >/dev/null && sh /usr/local/bin/creance-oauth status"
    )
}

pub(crate) fn open_session(profile: &str, instance: &str, client: Client) -> Result<(), String> {
    let status = creance_vm::vm::guest_script_ok_within(
        profile,
        instance,
        &start_script(client),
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

// Only outbound frames share this lock. A blocked browser read or an SSH
// shutdown must never have to wait for a writer to release the socket.
struct DesktopSocket {
    stream: TcpStream,
    frame: Mutex<Vec<u8>>,
}

impl DesktopSocket {
    fn new(stream: TcpStream) -> io::Result<Self> {
        stream.set_nodelay(true)?;
        Ok(Self {
            stream,
            frame: Mutex::new(Vec::new()),
        })
    }

    fn send(&self, opcode: u8, payload: &[u8]) -> io::Result<()> {
        // RFC 6455 §5.5 limits control frames to 125 bytes.
        if opcode == 0xA && payload.len() > 125 {
            return Err(io::ErrorKind::InvalidData.into());
        }
        // Coalesce header + payload, keeping the lock across short writes.
        // A Pong may go between two display records, never inside one.
        let mut frame = self.frame.lock().unwrap_or_else(|e| e.into_inner());
        frame.clear();
        ws::write_frame(&mut *frame, opcode, payload)?;
        if let Err(e) = (&self.stream).write_all(&frame) {
            // A partial frame cannot be followed by another frame.
            let _ = self.stream.shutdown(Shutdown::Both);
            return Err(e);
        }
        Ok(())
    }
}

// CD/1 records have a fixed header and one bounded payload. SSH read
// boundaries need not coincide with display updates or cursor messages.
fn pump_frames(socket: &DesktopSocket, mut guest: impl Read) {
    let mut record = Vec::new();
    loop {
        let mut header = [0; 16];
        if guest.read_exact(&mut header).is_err() || &header[..3] != b"CD\x01" || header[3] > 6 {
            break;
        }
        let size = u32::from_be_bytes(header[12..].try_into().unwrap()) as usize;
        if size > 16 * 1024 * 1024 || (header[3] == 6 && size > 65536) {
            break;
        }
        record.resize(16 + size, 0);
        record[..16].copy_from_slice(&header);
        if guest.read_exact(&mut record[16..]).is_err() || socket.send(2, &record).is_err() {
            break;
        }
    }
    let _ = socket.stream.shutdown(Shutdown::Both);
}

// Only one masked 16-byte command per message. Reject other sizes before
// allocating, and allow the three standard unfragmented control frames.
fn display_input(reader: &mut impl Read) -> Option<Frame> {
    let mut head = [0; 2];
    reader.read_exact(&mut head).ok()?;
    match head {
        [0x82, 0x90] | [0x88..=0x8a, 0x80..=0xfd] => {
            ws::read_frame(&mut head.as_slice().chain(reader))
        }
        _ => None,
    }
}

/// 在已升级的连接上跑桌面桥。阻塞至任一侧关闭。
pub fn run_bridge(
    mut stream: TcpStream,
    key: &str,
    profile: &str,
    expected: &str,
) -> Result<(), String> {
    let instance = crate::serve::running_instance(profile)?;
    crate::serve::check_instance(&instance, expected)?;
    let target = creance_vm::vm::ssh_target(profile, &instance)?;
    let _ = stream.set_read_timeout(None);
    let accept = ws::accept_key(key);
    let resp = format!(
        "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
    );
    stream
        .write_all(resp.as_bytes())
        .map_err(|e| e.to_string())?;

    let mut cmd = Command::new("ssh");
    creance_vm::vm::apply_ssh_options(&mut cmd, &target)?;
    use std::{
        os::{fd::OwnedFd, unix::net::UnixStream},
        time::Duration,
    };
    let socket = Arc::new(DesktopSocket::new(stream).map_err(|e| e.to_string())?);
    // A blocked SSH stdin must not hold a disconnected viewer indefinitely.
    let (mut input, rx) = UnixStream::pair().map_err(|e| e.to_string())?;
    input
        .set_write_timeout(Some(Duration::from_secs(2)))
        .map_err(|e| e.to_string())?;
    let mut child = cmd
        .args(["-o", "StrictHostKeyChecking=yes", "-T", "127.0.0.1"])
        .arg(bridge_command())
        .stdin(Stdio::from(OwnedFd::from(rx)))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    drop(cmd);
    let output = child.stdout.take().unwrap();
    let writer = Arc::clone(&socket);
    let pump = std::thread::spawn(move || pump_frames(&writer, output));
    loop {
        let result = match display_input(&mut &socket.stream) {
            Some(Frame::Binary(data)) => input.write_all(&data),
            Some(Frame::Ping(data)) => socket.send(0xa, &data),
            Some(Frame::Pong(_)) => continue,
            _ => break,
        };
        if result.is_err() {
            break;
        }
    }
    let _ = socket.stream.shutdown(Shutdown::Both);
    drop(input);
    // Deliver EOF first, so XTest can release held buttons and modifiers.
    for _ in 0..30 {
        if !matches!(child.try_wait(), Ok(None)) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let _ = child.kill();
    let _ = child.wait();
    let _ = pump.join();
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn connection() -> (TcpStream, TcpStream) {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let browser = TcpStream::connect(listener.local_addr().unwrap()).unwrap();
        let (server, _) = listener.accept().unwrap();
        for stream in [&server, &browser] {
            stream
                .set_read_timeout(Some(Duration::from_secs(2)))
                .unwrap();
            stream
                .set_write_timeout(Some(Duration::from_secs(2)))
                .unwrap();
        }
        (server, browser)
    }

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
        let (stream, mut browser) = connection();
        let deadline = stream.write_timeout().unwrap();
        let socket = Arc::new(DesktopSocket::new(stream).unwrap());
        assert!(
            socket.stream.nodelay().unwrap(),
            "desktop writes must disable Nagle"
        );
        assert_eq!(socket.stream.write_timeout().unwrap(), deadline);
        let writer = Arc::clone(&socket);
        let record = *b"CD\x01\0\0\0\0\0\x07\x80\x04\x38\0\0\0\0";
        let pump = std::thread::spawn(move || pump_frames(&writer, &record[..]));
        let mut bytes = Vec::new();
        browser.read_to_end(&mut bytes).unwrap();
        assert_eq!(bytes, [b"\x82\x10".as_slice(), &record].concat());
        assert_eq!((&socket.stream).read(&mut [0_u8; 1]).unwrap(), 0);
        pump.join().unwrap();
    }

    #[test]
    fn desktop_does_not_encode_oversized_ping_payloads_as_pongs() {
        let (stream, mut browser) = connection();
        let socket = DesktopSocket::new(stream).unwrap();
        assert!(socket.send(0xA, &[1; 126]).is_err());
        socket.send(0xA, &[2; 125]).unwrap();
        assert_eq!(
            ws::read_frame(&mut browser),
            Some(Frame::Pong(vec![2; 125]))
        );
    }

    #[test]
    fn desktop_parallel_binary_and_pong_writes_preserve_frame_boundaries() {
        let (stream, mut browser) = connection();
        let socket = DesktopSocket::new(stream).unwrap();
        let start = std::sync::Barrier::new(2);
        std::thread::scope(|scope| {
            scope.spawn(|| {
                start.wait();
                for i in 0..128 {
                    socket.send(0x2, &[i; 1024]).unwrap();
                }
            });
            scope.spawn(|| {
                start.wait();
                for i in 0..128 {
                    socket.send(0xA, &[i]).unwrap();
                }
            });
            let (mut data, mut pongs) = (0, 0);
            for _ in 0..256 {
                match ws::read_frame(&mut browser) {
                    Some(Frame::Binary(bytes)) => {
                        assert_eq!(bytes, [data; 1024]);
                        data += 1;
                    }
                    Some(Frame::Pong(bytes)) => {
                        assert_eq!(bytes, [pongs]);
                        pongs += 1;
                    }
                    _ => panic!("missing or interleaved desktop frame"),
                }
            }
            assert_eq!((data, pongs), (128, 128));
        });
    }

    #[test]
    fn display_stream_splits_coalesced_records_and_drops_truncated_or_oversized_input() {
        let hello = b"CD\x01\0\0\0\0\0\x07\x80\x04\x38\0\0\0\0";
        let tile = b"CD\x01\x01\0\0\0\0\0\x01\0\x01\0\0\0\x04RGBA";
        let mut buf = [hello.as_slice(), tile, tile].concat();
        buf.pop();
        let (s, mut browser) = connection();
        pump_frames(&DesktopSocket::new(s).unwrap(), &buf[..]);
        assert_eq!(
            ws::read_frame(&mut browser),
            Some(Frame::Binary(hello.to_vec()))
        );
        assert_eq!(
            ws::read_frame(&mut browser),
            Some(Frame::Binary(tile.to_vec()))
        );
        assert_eq!(ws::read_frame(&mut browser), None);
        for i in [0, 1, 2, 3, 12] {
            let mut bad = *hello;
            bad[i] = 255;
            let (s, mut browser) = connection();
            pump_frames(&DesktopSocket::new(s).unwrap(), &bad[..]);
            assert_eq!(ws::read_frame(&mut browser), None);
        }
    }

    #[test]
    fn desktop_scroll_records_are_bounded_and_forwarded_intact() {
        let scroll = b"CD\x01\x06\0\0\0\0\0\x10\0\x10\0\0\0\x0b\0\x01\0\0\0\x01\0\x10RGB";
        let (s, mut browser) = connection();
        pump_frames(&DesktopSocket::new(s).unwrap(), scroll.as_slice());
        assert_eq!(
            ws::read_frame(&mut browser),
            Some(Frame::Binary(scroll.to_vec()))
        );

        for (kind, size) in [(6, 65537_u32), (7, 0)] {
            let mut invalid = scroll[..16].to_vec();
            invalid[3] = kind;
            invalid[12..16].copy_from_slice(&size.to_be_bytes());
            invalid.resize(16 + size as usize, 0);
            let (s, mut browser) = connection();
            pump_frames(&DesktopSocket::new(s).unwrap(), invalid.as_slice());
            assert_eq!(ws::read_frame(&mut browser), None);
        }
    }

    #[test]
    fn display_input_requires_single_masked_frames() {
        let mut valid = vec![0x82, 0x90, 1, 2, 3, 4];
        valid.extend([0; 16]);
        assert!(
            matches!(display_input(&mut &valid[..]),Some(Frame::Binary(data)) if data.len()==16)
        );
        for (op, size) in [
            (0x02, 0x90),
            (0x82, 16),
            (0x82, 0x8f),
            (0x81, 0x90),
            (0x82, 0xfe),
            (0xc2, 0x90),
        ] {
            valid[0] = op;
            valid[1] = size;
            assert!(display_input(&mut &valid[..]).is_none());
        }
    }

    #[test]
    fn desktop_bridge_and_preflight_choose_the_same_helper() {
        let selector = creance_vm::display::SELECT;
        assert!(bridge_command().starts_with(selector));
        assert!(start_script(Client::Workbench { native: true }).starts_with(selector));
        assert!(!start_script(Client::OAuth).contains(selector));
    }

    #[test]
    fn old_guest_cannot_launch_an_invisible_app_or_disable_native_oauth() {
        for native in [true, false] {
            let script = start_script(Client::Workbench { native });
            let check = script.find(r#""$display_program" --check"#).unwrap();
            assert!(check < script.find("creance-oauth start").unwrap());
            let denied = script
                .replace(r#""$display_program" --check"#, "false")
                .replace("sh /usr/local/bin/creance-oauth", "echo unexpected");
            let output = Command::new("sh").args(["-c", &denied]).output().unwrap();
            assert_eq!(output.stdout, b"display-unavailable\n");
        }
        assert!(!start_script(Client::OAuth).contains("creance-display"));
        assert!(
            confirm_state(Ok("display-unavailable".into()), "up")
                .unwrap_err()
                .contains("显示组件")
        );
    }
}
