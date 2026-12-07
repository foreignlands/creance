//! Experimental AF_VSOCK stdio connector used as an ssh ProxyCommand.
//!
//! This is transport plumbing only: authentication remains sshd's job in the
//! guest. The connector is not selected by default while the end-to-end
//! health evidence required by the R4 network plan is still missing.

#![allow(unsafe_code)] // libc AF_VSOCK plumbing — fd lifetime audited

#[cfg(target_os = "linux")]
use std::io::{Read, Write};

/// Guest vsock port bridged to sshd by creance-sshwire.service.
pub const SSH_VSOCK_PORT: u32 = 2222;

#[cfg(target_os = "linux")]
const AF_VSOCK: i32 = 40;

#[cfg(target_os = "linux")]
#[repr(C)]
struct SockaddrVm {
    svm_family: u16,
    svm_reserved1: u16,
    svm_port: u32,
    svm_cid: u32,
    svm_zero: [u8; 4],
}

#[cfg(target_os = "linux")]
fn errno() -> String {
    std::io::Error::last_os_error().to_string()
}

#[cfg(target_os = "linux")]
fn connect(cid: u32, port: u32) -> Result<std::os::unix::io::OwnedFd, String> {
    use std::os::unix::io::{AsRawFd, FromRawFd};
    let fd = unsafe {
        libc::socket(
            AF_VSOCK,
            libc::SOCK_STREAM | libc::SOCK_CLOEXEC | libc::SOCK_NONBLOCK,
            0,
        )
    };
    if fd < 0 {
        return Err(format!("vsock socket: {}", errno()));
    }
    // Own the fd before any fallible connect step so every error path closes
    // it exactly once.
    let sock = unsafe { std::os::unix::io::OwnedFd::from_raw_fd(fd) };
    let addr = SockaddrVm {
        svm_family: AF_VSOCK as u16,
        svm_reserved1: 0,
        svm_port: port,
        svm_cid: cid,
        svm_zero: [0; 4],
    };
    let rc = unsafe {
        libc::connect(
            sock.as_raw_fd(),
            &addr as *const SockaddrVm as *const libc::sockaddr,
            std::mem::size_of::<SockaddrVm>() as u32,
        )
    };
    if rc != 0 {
        let err = std::io::Error::last_os_error();
        if err.raw_os_error() != Some(libc::EINPROGRESS) {
            return Err(format!("vsock connect cid={cid} port={port}: {err}"));
        }
        // ssh's ConnectTimeout does not cover ProxyCommand setup. A blocked
        // AF_VSOCK connect would otherwise wedge every control operation
        // forever; bound the kernel wait here.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let remaining = deadline.saturating_duration_since(std::time::Instant::now());
            if remaining.is_zero() {
                return Err(format!("vsock connect cid={cid} port={port}: timed out"));
            }
            let mut pfd = libc::pollfd {
                fd: sock.as_raw_fd(),
                events: libc::POLLOUT,
                revents: 0,
            };
            let ms = remaining.as_millis().clamp(1, i32::MAX as u128) as i32;
            let pr = unsafe { libc::poll(&mut pfd, 1, ms) };
            if pr > 0 {
                break;
            }
            if pr == 0 {
                return Err(format!("vsock connect cid={cid} port={port}: timed out"));
            }
            let err = std::io::Error::last_os_error();
            if err.raw_os_error() != Some(libc::EINTR) {
                return Err(format!("vsock connect poll cid={cid} port={port}: {err}"));
            }
        }
        let mut so_error: libc::c_int = 0;
        let mut len = std::mem::size_of::<libc::c_int>() as libc::socklen_t;
        let gr = unsafe {
            libc::getsockopt(
                sock.as_raw_fd(),
                libc::SOL_SOCKET,
                libc::SO_ERROR,
                &mut so_error as *mut libc::c_int as *mut libc::c_void,
                &mut len,
            )
        };
        if gr != 0 {
            return Err(format!("vsock connect status: {}", errno()));
        }
        if so_error != 0 {
            return Err(format!(
                "vsock connect cid={cid} port={port}: {}",
                std::io::Error::from_raw_os_error(so_error)
            ));
        }
    }

    // std::io::copy expects a blocking stream. Connect used NONBLOCK only
    // so its handshake could carry the explicit deadline above.
    let flags = unsafe { libc::fcntl(sock.as_raw_fd(), libc::F_GETFL) };
    if flags < 0 {
        return Err(format!("vsock fcntl get: {}", errno()));
    }
    if unsafe { libc::fcntl(sock.as_raw_fd(), libc::F_SETFL, flags & !libc::O_NONBLOCK) } < 0 {
        return Err(format!("vsock fcntl set: {}", errno()));
    }
    Ok(sock)
}

/// Bridges stdin/stdout to one vsock stream until EOF. Designed for ssh's
/// ProxyCommand contract; stderr is left for diagnostics.
#[cfg(target_os = "linux")]
pub fn stdio_bridge(cid: u32, port: u32) -> Result<(), String> {
    use std::os::unix::io::AsRawFd;
    let sock = connect(cid, port)?;
    let mut reader = std::fs::File::from(sock);
    let mut writer = reader.try_clone().map_err(|e| e.to_string())?;
    let write_raw = writer.as_raw_fd();

    // Full duplex is mandatory for ssh: a single blocking copy loop can
    // deadlock when both directions hit backpressure. stdin→vsock runs on
    // a helper thread; vsock→stdout stays on the main thread so remote EOF
    // terminates the ProxyCommand promptly.
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        let _ = std::io::copy(&mut input, &mut writer);
        unsafe { libc::shutdown(write_raw, libc::SHUT_WR) };
    });

    let mut output = std::io::stdout().lock();
    pump_frames(&mut reader, &mut output)
}

// stdout is buffered when it is a pipe (the ProxyCommand case). A plain
// io::copy only flushes at EOF, which hides even the ssh banner forever;
// flush every frame because ssh speaks binary records, not lines.
#[cfg(target_os = "linux")]
fn pump_frames<R: Read, W: Write>(reader: &mut R, writer: &mut W) -> Result<(), String> {
    let mut buf = [0u8; 16384];
    loop {
        let n = reader.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(());
        }
        writer.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        writer.flush().map_err(|e| e.to_string())?;
    }
}

#[cfg(all(test, target_os = "linux"))]
mod tests {
    use super::*;

    struct Chunked {
        bytes: &'static [u8],
    }

    impl Read for Chunked {
        fn read(&mut self, out: &mut [u8]) -> std::io::Result<usize> {
            let n = self.bytes.len().min(3).min(out.len());
            out[..n].copy_from_slice(&self.bytes[..n]);
            self.bytes = &self.bytes[n..];
            Ok(n)
        }
    }

    #[derive(Default)]
    struct Sink {
        bytes: Vec<u8>,
        flushes: usize,
    }

    impl Write for Sink {
        fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
            self.bytes.extend_from_slice(buf);
            Ok(buf.len())
        }

        fn flush(&mut self) -> std::io::Result<()> {
            self.flushes += 1;
            Ok(())
        }
    }

    #[test]
    fn proxy_frames_are_flushed_before_eof() {
        let mut input = Chunked { bytes: b"abcdefg" };
        let mut out = Sink::default();
        pump_frames(&mut input, &mut out).unwrap();
        assert_eq!(out.bytes, b"abcdefg");
        assert_eq!(out.flushes, 3);
    }
}

#[cfg(not(target_os = "linux"))]
pub fn stdio_bridge(_cid: u32, _port: u32) -> Result<(), String> {
    Err("vsock stdio bridge is Linux-only in this implementation".to_owned())
}
