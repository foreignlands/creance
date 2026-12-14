//! 宿主侧的伪终端。
//!
//! ssh 客户端把本地终端的窗口尺寸转告客体（`window-change`），但只在它
//! 真有一个本地终端的时候；没有哪个 `-o` 选项可以直接改客体的窗口。终端
//! 通道因此给自己的 ssh 配一个伪终端。
//!
//! 从端交给 ssh 当标准输入和输出，带着**一台普通终端的设置**（回显、按行、
//! 输出时给换行补回车）：ssh 把这份设置原样带给客体的伪终端，和在任何终端
//! 窗口里一样；连上以后它自己把从端切成 raw。各家宿主的默认设置不一样的地方
//! 钉成客体原来的值（`plain_terminal`）。主端留在这里：读的
//! 是 ssh 的输出，写的是业主的按键。窗口尺寸在生成进程的时候设好，之后每改
//! 一次就给 ssh 发一个 SIGWINCH。
//!
//! 父进程在生成之后不得再留着从端的描述符：留着一个，ssh 退出以后主端就
//! 读不到结尾，读它的线程不会结束。`spawn` 保证这一点。

#![allow(unsafe_code)] // libc 的伪终端调用：描述符都是本模块自己创建的

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;

/// `ptsname` writes its answer into one buffer of libc's own, so a
/// pseudo-terminal is opened one at a time in this process.
static OPENING: Mutex<()> = Mutex::new(());

pub struct Pty {
    /// The master: ssh's output is read here, the owner's keystrokes are
    /// written here.
    master: File,
    /// The slave's device name, to hand it to the child.
    path: CString,
    /// The window asked for before any process started; it is set on the
    /// slave when one does. Later sizes go to the terminal alone.
    cols: u16,
    rows: u16,
}

impl Pty {
    /// Prepares a pseudo-terminal for a window of `cols` by `rows`.
    pub fn open(cols: u16, rows: u16) -> io::Result<Self> {
        // Says which step failed, in the error's text.
        fn step<T>(name: &str, done: io::Result<T>) -> io::Result<T> {
            done.map_err(|e| io::Error::new(e.kind(), format!("{name}: {e}")))
        }
        let _one_at_a_time = OPENING.lock().unwrap_or_else(|e| e.into_inner());
        // SAFETY: creates one descriptor, checked before it is used.
        let fd = step("posix_openpt", unsafe {
            let fd = libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY);
            if fd < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(fd)
            }
        })?;
        // SAFETY: `fd` is what posix_openpt just returned; from here on
        // OwnedFd is what closes it.
        let master = unsafe { OwnedFd::from_raw_fd(fd) };
        // SAFETY: fcntl on a descriptor this function created.
        step("fcntl", unsafe {
            if libc::fcntl(fd, libc::F_SETFD, libc::FD_CLOEXEC) < 0 {
                Err(io::Error::last_os_error())
            } else {
                Ok(())
            }
        })?;
        // SAFETY: grantpt and unlockpt look at the master descriptor alone.
        for (name, done) in [
            ("grantpt", unsafe { libc::grantpt(fd) }),
            ("unlockpt", unsafe { libc::unlockpt(fd) }),
        ] {
            if done < 0 {
                return step(name, Err(io::Error::last_os_error()));
            }
        }
        // SAFETY: ptsname writes the slave's name into a buffer of libc's
        // own and returns its address. Nobody else opens a pseudo-terminal
        // while `OPENING` is held, so no other thread writes that buffer
        // now; it is read at once, and it ends in a NUL.
        let name = unsafe { libc::ptsname(fd) };
        if name.is_null() {
            return step("ptsname", Err(io::Error::last_os_error()));
        }
        // SAFETY: see above.
        let path = unsafe { CStr::from_ptr(name) };
        let path = step(
            "ptsname",
            CString::new(path.to_bytes()).map_err(|_| io::Error::other("a NUL in the name")),
        )?;
        Ok(Self {
            master: File::from(master),
            path,
            cols,
            rows,
        })
    }

    fn open_slave(&self, extra_flags: libc::c_int) -> io::Result<File> {
        // SAFETY: the path is the slave's device name, taken from ptsname;
        // O_NOCTTY keeps it from becoming anyone's controlling terminal.
        let fd = unsafe {
            libc::open(
                self.path.as_ptr(),
                libc::O_RDWR | libc::O_NOCTTY | extra_flags,
            )
        };
        if fd < 0 {
            return Err(io::Error::last_os_error());
        }
        // SAFETY: `fd` is what open just returned.
        Ok(File::from(unsafe { OwnedFd::from_raw_fd(fd) }))
    }

    /// Starts `cmd` with the pseudo-terminal as its standard input and output
    /// (standard error is whatever the caller set), the window being the one
    /// last asked for. The slave is let go of: when the command is dropped
    /// here, the descriptors it was given go with it, and none is kept in the
    /// parent. The child's exit is therefore the end of what
    /// [`Read`](Self) gives back.
    pub fn spawn(&self, mut cmd: Command) -> io::Result<Child> {
        let slave = self.open_slave(0)?;
        plain_terminal(slave.as_raw_fd())?;
        cmd.stdin(Stdio::from(slave.try_clone()?))
            .stdout(Stdio::from(slave));
        // Set while these descriptors still hold the slave: on macOS a size
        // set with no descriptor holding it is gone by the next open (read
        // back as 0 by 0).
        set_size(&self.path, self.cols, self.rows)?;
        let mut child = cmd.spawn()?;
        // Whether the Child hands these two back is the platform's business.
        drop(child.stdin.take());
        drop(child.stdout.take());
        drop(cmd);
        Ok(child)
    }

    /// Changes the window. The process is not told: that is
    /// [`window_change`](Self::window_change), which reads this size.
    pub fn resize(&mut self, cols: u16, rows: u16) -> io::Result<()> {
        set_size(&self.path, cols, rows)
    }

    /// The window as the terminal has it, asked of the slave: `(cols, rows)`.
    pub fn size(&self) -> io::Result<(u16, u16)> {
        let slave = self.open_slave(0)?;
        let mut size = libc::winsize {
            ws_row: 0,
            ws_col: 0,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY: TIOCGWINSZ writes one `winsize` at the address it is
        // given; the descriptor is the slave of this pseudo-terminal.
        if unsafe { libc::ioctl(slave.as_raw_fd(), libc::TIOCGWINSZ, &mut size) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok((size.ws_col, size.ws_row))
    }

    /// Tells one process that the window changed. ssh answers that by
    /// telling the guest; a process that is not waiting for the signal
    /// ignores it, which is SIGWINCH's default.
    pub fn window_change(&self, pid: u32) -> io::Result<()> {
        // SAFETY: the signal goes to the one pid the caller names.
        if unsafe { libc::kill(pid as libc::pid_t, libc::SIGWINCH) } < 0 {
            return Err(io::Error::last_os_error());
        }
        Ok(())
    }

    /// Another handle on the same master, for the thread that reads it.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            master: self.master.try_clone()?,
            path: self.path.clone(),
            cols: self.cols,
            rows: self.rows,
        })
    }

    /// The slave as a test sees it: not blocking, so a read that has nothing
    /// to give returns at once.
    #[cfg(test)]
    fn test_slave(&self) -> io::Result<File> {
        self.open_slave(libc::O_NONBLOCK)
    }
}

impl Read for Pty {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        self.master.read(buf)
    }
}

impl Write for Pty {
    fn write(&mut self, buf: &[u8]) -> io::Result<usize> {
        self.master.write(buf)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.master.flush()
    }
}

/// The settings a guest's terminal had before this module existed: the ssh
/// server's own defaults, since no modes came from a client without a
/// terminal. ssh hands over a real terminal's settings, and those differ by
/// host (macOS and Linux do not agree on four of them), so the four are
/// pinned here and the guest's terminal does not depend on the host.
fn plain_terminal(fd: std::os::fd::RawFd) -> io::Result<()> {
    let mut tio: libc::termios = unsafe { std::mem::zeroed() };
    // SAFETY: tcgetattr writes one `termios` at the address it is given;
    // the descriptor is the slave of a pseudo-terminal this module opened.
    if unsafe { libc::tcgetattr(fd, &mut tio) } < 0 {
        return Err(io::Error::last_os_error());
    }
    tio.c_iflag &= !(libc::IXANY | libc::IMAXBEL);
    tio.c_lflag |= libc::ECHOK;
    // SAFETY: the two speed calls write the given `termios` and nothing else.
    unsafe {
        libc::cfsetispeed(&mut tio, libc::B38400);
        libc::cfsetospeed(&mut tio, libc::B38400);
    }
    // SAFETY: tcsetattr reads one `termios` from the address it is given.
    if unsafe { libc::tcsetattr(fd, libc::TCSANOW, &tio) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Sets the window on the slave's side, the way `stty` does. On macOS the
/// master refuses this ioctl (`ENOTTY`) until the slave has been opened at
/// least once, so it is not done on the master.
fn set_size(path: &CStr, cols: u16, rows: u16) -> io::Result<()> {
    // SAFETY: the path is the slave's device name, taken from ptsname;
    // O_NOCTTY keeps it from becoming anyone's controlling terminal.
    let fd = unsafe { libc::open(path.as_ptr(), libc::O_RDWR | libc::O_NOCTTY) };
    if fd < 0 {
        return Err(io::Error::last_os_error());
    }
    let size = libc::winsize {
        ws_row: rows,
        ws_col: cols,
        ws_xpixel: 0,
        ws_ypixel: 0,
    };
    // SAFETY: TIOCSWINSZ reads one `winsize` from the address it is given;
    // the descriptor is the slave of a pseudo-terminal this module opened.
    let done = unsafe { libc::ioctl(fd, libc::TIOCSWINSZ, &size) };
    let failed = (done < 0).then(io::Error::last_os_error);
    // SAFETY: `fd` is what open just returned, still owned here.
    unsafe { libc::close(fd) };
    match failed {
        Some(e) => Err(e),
        None => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{Duration, Instant};

    /// Kills the stand-in when the test lets go of it, however the test ends.
    struct KillOnDrop(Child);

    impl Drop for KillOnDrop {
        fn drop(&mut self) {
            let _ = self.0.kill();
            let _ = self.0.wait();
        }
    }

    fn stand_in(pty: &Pty, script: &str) -> KillOnDrop {
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", script]).stderr(Stdio::null());
        KillOnDrop(pty.spawn(cmd).expect("the stand-in was not started"))
    }

    /// Reads the master until `want` shows up and gives back everything read.
    /// Ten seconds without it fails the test.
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

    fn size_of(slave: &File) -> (u16, u16) {
        let mut size = libc::winsize {
            ws_row: 0,
            ws_col: 0,
            ws_xpixel: 0,
            ws_ypixel: 0,
        };
        // SAFETY: TIOCGWINSZ writes one `winsize` at the address it is given.
        assert_eq!(
            unsafe { libc::ioctl(slave.as_raw_fd(), libc::TIOCGWINSZ, &mut size) },
            0
        );
        (size.ws_col, size.ws_row)
    }

    #[test]
    fn a_started_process_gets_a_plain_terminal_with_the_size_asked_for() {
        let mut pty = Pty::open(120, 40).expect("the pseudo-terminal was not opened");
        let _child = stand_in(&pty, "while :; do sleep 1; done");
        let mut slave = pty.test_slave().expect("the slave was not opened");
        assert_eq!(size_of(&slave), (120, 40));

        // What ssh hands the guest: a terminal that echoes, works by lines
        // and maps a newline on the way out.
        let mut tio: libc::termios = unsafe { std::mem::zeroed() };
        assert_eq!(unsafe { libc::tcgetattr(slave.as_raw_fd(), &mut tio) }, 0);
        for (flags, wanted) in [
            (tio.c_iflag, libc::ICRNL),
            (tio.c_oflag, libc::OPOST | libc::ONLCR),
            (tio.c_lflag, libc::ICANON | libc::ECHO | libc::ISIG),
        ] {
            assert_eq!(flags & wanted, wanted);
        }
        // And what the guest had before this module: none of the host's own
        // differences.
        assert_eq!(tio.c_iflag & (libc::IXANY | libc::IMAXBEL), 0);
        assert_ne!(tio.c_lflag & libc::ECHOK, 0);
        // SAFETY: cfgetispeed reads the given `termios` and nothing else.
        assert_eq!(unsafe { libc::cfgetispeed(&tio) }, libc::B38400);

        // The master's writing is the terminal's input; the slave's writing
        // is its output, with the carriage return the line discipline adds.
        pty.write_all(b"\n").expect("written to the master");
        let mut input = Vec::new();
        let deadline = Instant::now() + Duration::from_secs(5);
        while input.is_empty() {
            assert!(Instant::now() < deadline, "the slave read {input:?}");
            let mut buf = [0u8; 16];
            match slave.read(&mut buf) {
                Ok(0) => panic!("the slave is at its end"),
                Ok(n) => input.extend_from_slice(&buf[..n]),
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {
                    std::thread::sleep(Duration::from_millis(5))
                }
                Err(e) => panic!("the slave did not read: {e}"),
            }
        }
        assert_eq!(input, b"\n");
        slave.write_all(b"ok\n").expect("written to the slave");
        let output = read_until(&pty, b"ok\r\n");
        assert!(output.ends_with(b"ok\r\n"), "{output:?}");

        // A resize lands on the terminal the process has.
        pty.resize(100, 30).expect("resized");
        assert_eq!(size_of(&slave), (100, 30));
    }

    #[test]
    fn after_the_spawn_the_parent_holds_no_slave_so_the_end_is_seen() {
        let pty = Pty::open(80, 24).expect("the pseudo-terminal was not opened");
        let mut cmd = Command::new("/bin/sh");
        cmd.args(["-c", "exit 0"]);
        let mut child = pty.spawn(cmd).expect("the stand-in was not started");
        child.wait().expect("waited for the stand-in");

        let mut reader = pty.try_clone().expect("a second handle on the master");
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let mut buf = [0u8; 16];
            let _ = tx.send(reader.read(&mut buf));
        });
        // The end is a clean zero or an error saying the other side is gone;
        // what it must not be is a read that never returns.
        match rx.recv_timeout(Duration::from_secs(10)) {
            Ok(Ok(0)) => {}
            Ok(Err(_)) => {}
            Ok(Ok(n)) => panic!("the master still gave {n} bytes"),
            Err(_) => panic!("the master never came to its end: a slave was left open"),
        }
    }

    #[test]
    fn a_resize_sets_the_size_and_the_signal_reaches_the_process() {
        let mut pty = Pty::open(80, 24).expect("the pseudo-terminal was not opened");
        let child = stand_in(
            &pty,
            r#"trap "echo WINDOW-CHANGED" WINCH; echo ready; while :; do sleep 0.2; done"#,
        );
        read_until(&pty, b"ready");
        pty.resize(132, 43).expect("resized");
        pty.window_change(child.0.id()).expect("signalled");
        assert!(
            read_until(&pty, b"WINDOW-CHANGED")
                .windows(14)
                .any(|w| w == b"WINDOW-CHANGED")
        );
        let slave = pty.test_slave().expect("the slave was not opened");
        assert_eq!(size_of(&slave), (132, 43));
    }
}
