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
//! 读不到结尾，读它的线程不会结束。`spawn` 保证这一点；子进程那边也只拿到它
//! 该有的两个（`O_CLOEXEC`，F-186）。
//!
//! resize 帧来得比任何终端重画都快：每个都要开一次从端、一次 ioctl、给 ssh
//! 一个信号，ssh 再转告客体一次。同一尺寸的帧不动，挨得比
//! [`RESIZE_MIN_INTERVAL`] 近的帧并成最后一帧，由一个自己的线程在间隔之后
//! 落到终端上——最后一帧总会落地（F-185）。
//! 终端自己没了的时候（会话结束），还欠着的尺寸跟着作废：那个
//! 线程对窗口只有弱引用，没有句柄留着它就什么也不碰。

#![allow(unsafe_code)] // libc 的伪终端调用：描述符都是本模块自己创建的

use std::ffi::{CStr, CString};
use std::fs::File;
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, FromRawFd, OwnedFd};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, Mutex, Weak};
use std::time::{Duration, Instant};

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
    /// slave when one does.
    start: (u16, u16),
    /// What the terminal's window is and what it is about to be; shared with
    /// the thread that gives it what a burst of frames left pending.
    window: Arc<Mutex<Window>>,
}

/// How close together two window changes may reach the terminal (F-185).
pub const RESIZE_MIN_INTERVAL: Duration = Duration::from_millis(50);

/// The window as this handle keeps track of it.
#[derive(Default)]
struct Window {
    /// The size the terminal was last given.
    applied: Option<(u16, u16)>,
    /// The newest size not given yet.
    pending: Option<(u16, u16)>,
    last_applied: Option<Instant>,
    /// Whether a thread is waiting to give what is pending.
    draining: bool,
    /// How many times the terminal was told, in all.
    applications: u32,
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
            start: (cols, rows),
            window: Arc::new(Mutex::new(Window::default())),
        })
    }

    /// Every slave this module opens for itself closes on exec: the ones the
    /// child is given are copied onto 0 and 1 by `Command`, and without this
    /// the originals stayed open in the child too (F-186).
    fn open_slave(&self, extra_flags: libc::c_int) -> io::Result<File> {
        // SAFETY: the path is the slave's device name, taken from ptsname;
        // O_NOCTTY keeps it from becoming anyone's controlling terminal.
        let fd = unsafe {
            libc::open(
                self.path.as_ptr(),
                libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC | extra_flags,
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
        set_size(&self.path, self.start.0, self.start.1)?;
        {
            let mut window = self.window.lock().unwrap_or_else(|e| e.into_inner());
            window.applied = Some(self.start);
            window.last_applied = Some(Instant::now());
            window.applications += 1;
        }
        let mut child = cmd.spawn()?;
        // Whether the Child hands these two back is the platform's business.
        drop(child.stdin.take());
        drop(child.stdout.take());
        drop(cmd);
        Ok(child)
    }

    /// Changes the window and tells `pid`, the process on the terminal (ssh
    /// answers by telling the guest). A frame with the size the terminal
    /// already has changes nothing; frames closer together than
    /// [`RESIZE_MIN_INTERVAL`] are folded into the last of them, which goes
    /// out once the interval is over, so the last size always lands (F-185).
    /// `pid` 0 resizes without telling anyone.
    pub fn resize(&self, cols: u16, rows: u16, pid: u32) -> io::Result<()> {
        let mut window = self.window.lock().unwrap_or_else(|e| e.into_inner());
        if window.applied == Some((cols, rows)) && window.pending.is_none() {
            return Ok(());
        }
        let just_now = window
            .last_applied
            .is_some_and(|at| at.elapsed() < RESIZE_MIN_INTERVAL);
        if !window.draining && !just_now {
            return apply(&self.path, &mut window, cols, rows, pid);
        }
        window.pending = Some((cols, rows));
        if !window.draining {
            window.draining = true;
            // A weak hold: the thread must not be what keeps the window
            // here after its last handle is let go of.
            let shared = Arc::downgrade(&self.window);
            let path = self.path.clone();
            let spawned = std::thread::Builder::new()
                .name("creance-pty-resize".to_owned())
                .spawn(move || drain(shared, &path, pid));
            if spawned.is_err() {
                // No thread to leave it to: the size goes out now instead.
                window.pending = None;
                window.draining = false;
                return apply(&self.path, &mut window, cols, rows, pid);
            }
        }
        Ok(())
    }

    /// How many times the terminal was told its window, in all.
    #[cfg(test)]
    fn applications(&self) -> u32 {
        self.window
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .applications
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

    /// Another handle on the same master, for the thread that reads it.
    pub fn try_clone(&self) -> io::Result<Self> {
        Ok(Self {
            master: self.master.try_clone()?,
            path: self.path.clone(),
            start: self.start,
            window: Arc::clone(&self.window),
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

/// Gives the terminal a size and the process on it a SIGWINCH, and writes
/// down that it was told. ssh answers the signal by telling the guest; a
/// process that is not waiting for it ignores it, which is SIGWINCH's
/// default.
fn apply(path: &CStr, window: &mut Window, cols: u16, rows: u16, pid: u32) -> io::Result<()> {
    set_size(path, cols, rows).and_then(|()| signal(pid))?;
    // Written down only once told: a size that did not reach the terminal
    // is not one the same size again can be dropped for.
    window.applied = Some((cols, rows));
    window.last_applied = Some(Instant::now());
    window.applications += 1;
    Ok(())
}

fn signal(pid: u32) -> io::Result<()> {
    if pid == 0 {
        return Ok(());
    }
    // SAFETY: the signal goes to the one pid the caller names.
    if unsafe { libc::kill(pid as libc::pid_t, libc::SIGWINCH) } < 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

/// Gives the terminal what a burst of frames left pending, one size per
/// interval, and stops once nothing is left — or once no handle on the
/// pseudo-terminal is left, when there is nothing to give it to.
fn drain(window: Weak<Mutex<Window>>, path: &CStr, pid: u32) {
    loop {
        std::thread::sleep(RESIZE_MIN_INTERVAL);
        let Some(window) = window.upgrade() else {
            return;
        };
        let mut window = window.lock().unwrap_or_else(|e| e.into_inner());
        match window.pending.take() {
            Some((cols, rows)) => {
                let _ = apply(path, &mut window, cols, rows, pid);
            }
            None => {
                window.draining = false;
                return;
            }
        }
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
    // O_NOCTTY keeps it from becoming anyone's controlling terminal; this
    // one closes on exec, so no child of another thread inherits it.
    let fd = unsafe {
        libc::open(
            path.as_ptr(),
            libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC,
        )
    };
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

    /// Waits until the terminal has been told `times` times in all; five
    /// seconds without it fails the test.
    fn wait_told(pty: &Pty, times: u32) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while pty.applications() < times && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(
            pty.applications(),
            times,
            "the terminal was not told in time"
        );
    }

    /// Lets the interval after the start pass, so that what a test measures
    /// is not folded into the size the process started with.
    fn settle() {
        std::thread::sleep(RESIZE_MIN_INTERVAL * 2);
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

        // A resize lands on the terminal the process has. This one comes
        // within the interval after the start, so it is the next tick that
        // gives it.
        let told = pty.applications();
        pty.resize(100, 30, 0).expect("resized");
        wait_told(&pty, told + 1);
        assert_eq!(size_of(&slave), (100, 30));
    }

    /// F-186: `Command` copies the slave onto 0 and 1 for the child; the
    /// originals used to stay open there too, for want of CLOEXEC, and
    /// whatever the child started in turn got them. The stand-in asks about
    /// each descriptor by name with the shell's own builtins — a command that
    /// opened one to look (as `ls /dev/fd` does) would list its own — and
    /// holds one it says so itself, which shows the asking sees what is held.
    #[test]
    fn the_child_keeps_only_the_slave_it_was_given() {
        let pty = Pty::open(80, 24).expect("the pseudo-terminal was not opened");
        let _child = stand_in(
            &pty,
            "exec 9>/dev/null; for n in 3 4 5 6 7 8 9; do [ -e /dev/fd/$n ] && echo held $n; done; echo END",
        );
        let said = String::from_utf8_lossy(&read_until(&pty, b"END")).into_owned();
        let held: Vec<&str> = said
            .lines()
            .filter(|line| line.starts_with("held "))
            .collect();
        assert_eq!(held, ["held 9"], "{said:?}");
    }

    /// F-185. A page can send resize frames faster than any terminal
    /// redraws. The same size again changes nothing, right away or long
    /// after; a different size long after goes out at once; a burst within
    /// the interval reaches the terminal at most once more, after the
    /// interval, and the last size is the one that lands; and once the burst
    /// is over a single frame goes out at once again.
    #[test]
    fn a_burst_of_resizes_is_folded_and_the_last_size_lands() {
        let pty = Pty::open(80, 24).expect("the pseudo-terminal was not opened");
        let child = stand_in(&pty, "while :; do sleep 1; done");
        let pid = child.0.id();
        settle();
        let told = pty.applications();
        pty.resize(100, 30, pid).expect("resized");
        assert_eq!(pty.applications(), told + 1);
        // The same size again, right away and once the interval is over —
        // when a size that is not the terminal's would go out at once.
        pty.resize(100, 30, pid).expect("resized");
        std::thread::sleep(RESIZE_MIN_INTERVAL * 2);
        pty.resize(100, 30, pid).expect("resized");
        assert_eq!(pty.applications(), told + 1, "the same size told it again");
        // A different size, long after: at once.
        pty.resize(101, 31, pid).expect("resized");
        assert_eq!(pty.applications(), told + 2);

        let burst: Vec<(u16, u16)> = (0..200)
            .map(|i| (90 + (i % 50) as u16, 30 + (i % 20) as u16))
            .collect();
        let (last_cols, last_rows) = *burst.last().expect("a burst");
        for (cols, rows) in &burst {
            pty.resize(*cols, *rows, pid).expect("resized");
        }
        // The burst begins inside the interval of the resize before it, so
        // none of it goes out at once.
        let during = pty.applications();
        assert!(
            during <= told + 2,
            "a burst of 200 told the terminal {} times in all",
            during - told
        );

        // The last size goes out by itself, without another frame.
        wait_told(&pty, told + 3);
        assert_eq!(pty.size().expect("the size"), (last_cols, last_rows));

        // And then it is quiet.
        std::thread::sleep(RESIZE_MIN_INTERVAL * 3);
        assert_eq!(pty.applications(), told + 3);
        assert!(
            !pty.window.lock().unwrap().draining,
            "the drain thread stayed"
        );

        // Much later one more frame goes out at once, as a single frame does.
        pty.resize(120, 40, pid).expect("resized");
        assert_eq!(
            pty.applications(),
            told + 4,
            "the frame after the burst waited"
        );
        assert_eq!(pty.size().expect("the size"), (120, 40));
    }

    #[test]
    fn a_resize_long_after_the_last_one_goes_out_at_once() {
        let pty = Pty::open(80, 24).expect("the pseudo-terminal was not opened");
        let child = stand_in(&pty, "while :; do sleep 1; done");
        let told = pty.applications();
        settle();
        pty.resize(100, 30, child.0.id()).expect("resized");
        assert_eq!(pty.applications(), told + 1);
        assert_eq!(pty.size().expect("the size"), (100, 30));
    }

    /// A size still owed when the terminal is let go of is not given later:
    /// by then the device may be someone else's and the pid someone else's
    /// too. A copy of the master's descriptor keeps the device in place once
    /// the handles are let go of — there for the taking, as another
    /// terminal's would be by then. The stand-in writes each signal to a
    /// file of its own, since the terminal it would write to is the thing
    /// that goes away; it counts the signals, which is all this asks of it
    /// — when each one was sent is read off the terminal's own count.
    #[test]
    fn a_size_owed_when_the_terminal_is_let_go_of_is_not_given_afterwards() {
        static LOGS: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
        let log = std::env::temp_dir().join(format!(
            "creance-pty-{}-{}.log",
            std::process::id(),
            LOGS.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
        let _ = std::fs::remove_file(&log);
        let script = format!(
            "trap 'echo told >> {}' WINCH; echo ready; while :; do sleep 0.05; done",
            log.display()
        );
        let pty = Pty::open(80, 24).expect("the pseudo-terminal was not opened");
        let child = stand_in(&pty, &script);
        let pid = child.0.id();
        read_until(&pty, b"ready");
        settle();

        // One goes out at once; the next, inside the interval, is owed.
        let told = pty.applications();
        pty.resize(100, 30, pid).expect("resized");
        assert_eq!(pty.applications(), told + 1);
        pty.resize(110, 35, pid).expect("resized");
        assert_eq!(
            pty.applications(),
            told + 1,
            "the frame inside the interval went out at once"
        );
        assert!(
            pty.window.lock().unwrap().pending.is_some(),
            "nothing was owed"
        );

        // The terminal goes, and with it what was owed.
        // SAFETY: fcntl copies a descriptor this test's own terminal holds;
        // the copy is closed below whatever came of it. Close-on-exec, like
        // every descriptor a test opens: without it the copy was inherited
        // by a stand-in another test spawned meanwhile (the hosted macOS
        // runner showed it: the child held one descriptor more than it was
        // given, and that was this test's doing, not the spawn's).
        let kept = unsafe { libc::fcntl(pty.master.as_raw_fd(), libc::F_DUPFD_CLOEXEC, 0) };
        assert!(kept >= 0, "the master's descriptor was not copied");
        drop(pty);
        std::thread::sleep(RESIZE_MIN_INTERVAL * 4 + Duration::from_millis(300));
        let said: usize = std::fs::read_to_string(&log)
            .unwrap_or_default()
            .lines()
            .filter(|line| *line == "told")
            .count();
        assert_eq!(said, 1, "a size was given after the terminal was let go of");
        // SAFETY: `kept` is what dup gave back above, closed once here.
        unsafe { libc::close(kept) };
        let _ = std::fs::remove_file(&log);
    }

    /// A size that could not be given is not written down as given: asked
    /// for again, it is tried again instead of being dropped as the size the
    /// terminal already has.
    #[test]
    fn a_size_that_did_not_reach_the_terminal_is_tried_again_next_time() {
        let mut pty = Pty::open(80, 24).expect("the pseudo-terminal was not opened");
        let _child = stand_in(&pty, "while :; do sleep 1; done");
        settle();
        // The terminal cannot be reached: its name is no longer one.
        pty.path = CString::new("/dev/pts/none-such").expect("a name");
        assert!(pty.resize(100, 30, 0).is_err());
        assert!(
            pty.resize(100, 30, 0).is_err(),
            "the size that never reached the terminal was dropped for"
        );
    }
}
