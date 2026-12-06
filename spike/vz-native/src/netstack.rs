use std::collections::VecDeque;
use std::fs::OpenOptions;
use std::io::{Read, Write};
use std::net::{Shutdown, SocketAddr, TcpStream};
use std::os::fd::RawFd;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{mpsc, Arc, Mutex};
use std::time::{Duration as StdDuration, Instant as StdInstant};

use anyhow::{bail, Context, Result};
use smoltcp::iface::{Config, Interface, SocketSet};
use smoltcp::phy::{Device, DeviceCapabilities, Medium};
use smoltcp::socket::{tcp, udp};
use smoltcp::time::{Duration, Instant};
use smoltcp::wire::{EthernetAddress, IpAddress, IpCidr, Ipv4Address};

pub const SOCKS_PORT: u16 = 1080;
pub const DNS_PORT: u16 = 53;
const CONNS: usize = 4;

#[derive(Default, Debug, Clone, serde::Serialize)]
pub struct NetstackStats {
    pub rx_frames: u64,
    pub tx_frames: u64,
    pub foreign_ipv4_frames: u64,
    pub foreign_tcp_bytes: u64,
    pub foreign_udp_bytes: u64,
    pub socks_accepted: u64,
    pub socks_connected: u64,
    pub socks_failed: u64,
    pub dns_queries: u64,
    pub dns_answered: u64,
    pub dns_failed: u64,
}

pub struct NetstackConfig {
    pub fd: RawFd,
    pub host_mac: [u8; 6],
    pub gateway_ip: [u8; 4],
    pub mihomo_port: u16,
    pub log_path: PathBuf,
    pub stats: Arc<Mutex<NetstackStats>>,
    pub stop: Arc<AtomicBool>,
}

pub fn run_netstack(cfg: NetstackConfig) -> Result<()> {
    set_nonblocking(cfg.fd, true)?;
    log_line(&cfg.log_path, "netstack started")?;

    let mut device = UnixDgramDevice {
        fd: cfg.fd,
        stats: cfg.stats.clone(),
    };
    let mut config = Config::new(EthernetAddress(cfg.host_mac).into());
    config.random_seed = 0x767a_7370_696b_65;
    let mut iface = Interface::new(config, &mut device, Instant::now());
    let gateway = Ipv4Address::new(
        cfg.gateway_ip[0],
        cfg.gateway_ip[1],
        cfg.gateway_ip[2],
        cfg.gateway_ip[3],
    );
    iface.update_ip_addrs(|addrs| {
        addrs
            .push(IpCidr::new(IpAddress::Ipv4(gateway), 24))
            .expect("add gateway address");
    });

    let mut sockets = SocketSet::new(vec![]);
    let mut conns = Vec::new();
    for _ in 0..CONNS {
        let rx = tcp::SocketBuffer::new(vec![0; 32 * 1024]);
        let tx = tcp::SocketBuffer::new(vec![0; 32 * 1024]);
        let handle = sockets.add(tcp::Socket::new(rx, tx));
        conns.push(SocksConn::new(handle));
    }

    let udp_rx = udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 16], vec![0; 32 * 1024]);
    let udp_tx = udp::PacketBuffer::new(vec![udp::PacketMetadata::EMPTY; 16], vec![0; 32 * 1024]);
    let dns_handle = sockets.add(udp::Socket::new(udp_rx, udp_tx));

    let mut pending_dns: Vec<PendingDns> = Vec::new();
    let started = StdInstant::now();
    while !cfg.stop.load(Ordering::Relaxed) {
        let timestamp = Instant::now();
        iface.poll(timestamp, &mut device, &mut sockets);

        for conn in &mut conns {
            service_socks_conn(&mut sockets, conn, cfg.mihomo_port, &cfg.stats, &cfg.log_path);
        }
        service_dns(
            &mut sockets,
            dns_handle,
            cfg.mihomo_port,
            &mut pending_dns,
            &cfg.stats,
            &cfg.log_path,
        );

        let delay = iface
            .poll_delay(timestamp, &sockets)
            .unwrap_or(Duration::from_millis(10));
        let sleep_ms = delay.total_millis().min(10).max(1);
        std::thread::sleep(StdDuration::from_millis(sleep_ms));
        if started.elapsed() > StdDuration::from_secs(3600 * 24) {
            break;
        }
    }
    log_line(&cfg.log_path, "netstack stopped")?;
    Ok(())
}

struct PendingDns {
    meta: udp::UdpMetadata,
    rx: mpsc::Receiver<Result<Vec<u8>, String>>,
}

fn service_dns(
    sockets: &mut SocketSet<'_>,
    dns_handle: smoltcp::iface::SocketHandle,
    mihomo_port: u16,
    pending: &mut Vec<PendingDns>,
    stats: &Arc<Mutex<NetstackStats>>,
    log_path: &PathBuf,
) {
    let socket = sockets.get_mut::<udp::Socket>(dns_handle);
    if !socket.is_open() {
        if let Err(e) = socket.bind(DNS_PORT) {
            let _ = log_line(log_path, &format!("dns bind failed: {e}"));
        }
    }

    let mut buf = [0u8; 2048];
    loop {
        match socket.recv_slice(&mut buf) {
            Ok((n, meta)) => {
                stats.lock().unwrap().dns_queries += 1;
                let query = buf[..n].to_vec();
                let (tx, rx) = mpsc::channel();
                std::thread::spawn(move || {
                    let result = dns_over_tcp_via_mihomo(mihomo_port, &query).map_err(|e| e.to_string());
                    let _ = tx.send(result);
                });
                pending.push(PendingDns { meta, rx });
            }
            Err(_) => break,
        }
    }

    let mut i = 0;
    while i < pending.len() {
        match pending[i].rx.try_recv() {
            Ok(Ok(answer)) => {
                let meta = pending[i].meta;
                if socket.send_slice(&answer, meta).is_ok() {
                    stats.lock().unwrap().dns_answered += 1;
                } else {
                    stats.lock().unwrap().dns_failed += 1;
                }
                pending.remove(i);
            }
            Ok(Err(e)) => {
                stats.lock().unwrap().dns_failed += 1;
                let _ = log_line(log_path, &format!("dns upstream failed: {e}"));
                pending.remove(i);
            }
            Err(mpsc::TryRecvError::Empty) => i += 1,
            Err(mpsc::TryRecvError::Disconnected) => {
                stats.lock().unwrap().dns_failed += 1;
                pending.remove(i);
            }
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
enum SocksState {
    Greeting,
    Request,
    Established,
    Closing,
}

struct SocksConn {
    handle: smoltcp::iface::SocketHandle,
    state: SocksState,
    handshake: Vec<u8>,
    to_upstream: VecDeque<u8>,
    to_guest: VecDeque<u8>,
    upstream: Option<TcpStream>,
    target: String,
    active_logged: bool,
}

impl SocksConn {
    fn new(handle: smoltcp::iface::SocketHandle) -> Self {
        Self {
            handle,
            state: SocksState::Greeting,
            handshake: Vec::new(),
            to_upstream: VecDeque::new(),
            to_guest: VecDeque::new(),
            upstream: None,
            target: String::new(),
            active_logged: false,
        }
    }

    fn reset(&mut self) {
        self.state = SocksState::Greeting;
        self.handshake.clear();
        self.to_upstream.clear();
        self.to_guest.clear();
        self.upstream = None;
        self.target.clear();
        self.active_logged = false;
    }
}

fn service_socks_conn(
    sockets: &mut SocketSet<'_>,
    conn: &mut SocksConn,
    mihomo_port: u16,
    stats: &Arc<Mutex<NetstackStats>>,
    log_path: &PathBuf,
) {
    let socket = sockets.get_mut::<tcp::Socket>(conn.handle);
    if !socket.is_open() {
        if conn.state == SocksState::Closing || conn.upstream.is_some() {
            conn.reset();
        }
        if let Err(e) = socket.listen(SOCKS_PORT) {
            let _ = log_line(log_path, &format!("socks listen failed: {e}"));
        }
        return;
    }

    if socket.is_active() && !conn.active_logged {
        conn.active_logged = true;
        stats.lock().unwrap().socks_accepted += 1;
        let _ = log_line(log_path, "socks TCP connection accepted");
    }

    if socket.may_recv() {
        let mut buf = [0u8; 8192];
        match socket.recv_slice(&mut buf) {
            Ok(0) => {}
            Ok(n) => {
                if conn.state == SocksState::Established {
                    conn.to_upstream.extend(&buf[..n]);
                } else {
                    conn.handshake.extend_from_slice(&buf[..n]);
                }
            }
            Err(_) => {}
        }
    }

    match conn.state {
        SocksState::Greeting => {
            if let Some(reply) = parse_greeting(&mut conn.handshake) {
                conn.to_guest.extend(reply);
                conn.state = SocksState::Request;
            }
        }
        SocksState::Request => {
            if let Some((host, port)) = parse_connect_request(&mut conn.handshake) {
                conn.target = format!("{host}:{port}");
                match connect_via_mihomo(mihomo_port, &host, port) {
                    Ok(stream) => {
                        conn.upstream = Some(stream);
                        conn.to_guest.extend(socks_success_reply(port));
                        if !conn.handshake.is_empty() {
                            conn.to_upstream.extend(conn.handshake.drain(..));
                        }
                        conn.state = SocksState::Established;
                        stats.lock().unwrap().socks_connected += 1;
                        let _ = log_line(log_path, &format!("socks connected target={}", conn.target));
                    }
                    Err(e) => {
                        conn.to_guest.extend(socks_failure_reply());
                        conn.state = SocksState::Closing;
                        stats.lock().unwrap().socks_failed += 1;
                        let _ = log_line(
                            log_path,
                            &format!("socks upstream connect failed target={} error={e:#}", conn.target),
                        );
                    }
                }
            }
        }
        SocksState::Established => {}
        SocksState::Closing => {}
    }

    if conn.state == SocksState::Established {
        pump_upstream(socket, conn);
    }

    if socket.can_send() && !conn.to_guest.is_empty() {
        let len = conn.to_guest.len().min(4096);
        let mut buf = Vec::with_capacity(len);
        for _ in 0..len {
            if let Some(b) = conn.to_guest.pop_front() {
                buf.push(b);
            }
        }
        match socket.send_slice(&buf) {
            Ok(sent) => {
                if sent < buf.len() {
                    for b in buf[sent..].iter().rev() {
                        conn.to_guest.push_front(*b);
                    }
                }
            }
            Err(_) => {
                for b in buf.iter().rev() {
                    conn.to_guest.push_front(*b);
                }
            }
        }
    }

    if conn.state == SocksState::Closing && conn.to_guest.is_empty() {
        socket.close();
    }
    if (!socket.is_active() && conn.state == SocksState::Established) || (!socket.may_recv() && !socket.may_send()) {
        if let Some(upstream) = conn.upstream.take() {
            let _ = upstream.shutdown(Shutdown::Both);
        }
    }
}

fn pump_upstream(socket: &mut tcp::Socket, conn: &mut SocksConn) {
    if let Some(upstream) = conn.upstream.as_mut() {
        while !conn.to_upstream.is_empty() {
            let len = conn.to_upstream.len().min(8192);
            let mut buf = Vec::with_capacity(len);
            for _ in 0..len {
                if let Some(b) = conn.to_upstream.pop_front() {
                    buf.push(b);
                }
            }
            match upstream.write(&buf) {
                Ok(0) => break,
                Ok(n) => {
                    if n < buf.len() {
                        for b in buf[n..].iter().rev() {
                            conn.to_upstream.push_front(*b);
                        }
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                    for b in buf.iter().rev() {
                        conn.to_upstream.push_front(*b);
                    }
                    break;
                }
                Err(_) => {
                    conn.state = SocksState::Closing;
                    socket.close();
                    return;
                }
            }
        }

        let mut buf = [0u8; 8192];
        loop {
            match upstream.read(&mut buf) {
                Ok(0) => {
                    conn.state = SocksState::Closing;
                    socket.close();
                    return;
                }
                Ok(n) => {
                    conn.to_guest.extend(&buf[..n]);
                    if n < buf.len() {
                        break;
                    }
                }
                Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                Err(_) => {
                    conn.state = SocksState::Closing;
                    socket.close();
                    return;
                }
            }
        }
    }
}

fn parse_greeting(buf: &mut Vec<u8>) -> Option<[u8; 2]> {
    if buf.len() < 2 {
        return None;
    }
    if buf[0] != 5 {
        buf.clear();
        return None;
    }
    let n = buf[1] as usize;
    if buf.len() < 2 + n {
        return None;
    }
    buf.drain(..2 + n);
    Some([5, 0])
}

fn parse_connect_request(buf: &mut Vec<u8>) -> Option<(String, u16)> {
    if buf.len() < 4 {
        return None;
    }
    if buf[0] != 5 || buf[1] != 1 {
        buf.clear();
        return None;
    }
    let atyp = buf[3];
    let (host, host_len) = match atyp {
        1 => {
            if buf.len() < 4 + 4 + 2 {
                return None;
            }
            (format!("{}.{}.{}.{}", buf[4], buf[5], buf[6], buf[7]), 4)
        }
        3 => {
            let len = buf[4] as usize;
            if buf.len() < 5 + len + 2 {
                return None;
            }
            (String::from_utf8_lossy(&buf[5..5 + len]).to_string(), 1 + len)
        }
        _ => {
            buf.clear();
            return None;
        }
    };
    let port_off = 4 + host_len;
    let port = u16::from_be_bytes([buf[port_off], buf[port_off + 1]]);
    buf.drain(..port_off + 2);
    Some((host, port))
}

fn socks_success_reply(port: u16) -> [u8; 10] {
    let port_bytes = port.to_be_bytes();
    [5, 0, 0, 1, 10, 20, 30, 1, port_bytes[0], port_bytes[1]]
}

fn socks_failure_reply() -> [u8; 10] {
    [5, 5, 0, 1, 0, 0, 0, 0, 0, 0]
}

fn connect_via_mihomo(mihomo_port: u16, host: &str, port: u16) -> Result<TcpStream> {
    let addr = SocketAddr::from(([127, 0, 0, 1], mihomo_port));
    let mut stream = TcpStream::connect_timeout(&addr, StdDuration::from_secs(2))
        .context("connect host mihomo loopback")?;
    stream.set_read_timeout(Some(StdDuration::from_secs(4)))?;
    stream.set_write_timeout(Some(StdDuration::from_secs(4)))?;
    stream.write_all(&[5, 1, 0])?;
    let mut reply = [0u8; 2];
    stream.read_exact(&mut reply)?;
    if reply != [5, 0] {
        bail!("mihomo socks greeting rejected: {reply:?}");
    }

    let mut req = vec![5, 1, 0];
    if let Ok(ip) = host.parse::<std::net::Ipv4Addr>() {
        req.push(1);
        req.extend(ip.octets());
    } else {
        let bytes = host.as_bytes();
        if bytes.len() > 255 {
            bail!("target host name too long");
        }
        req.push(3);
        req.push(bytes.len() as u8);
        req.extend(bytes);
    }
    req.extend(port.to_be_bytes());
    stream.write_all(&req)?;

    let mut head = [0u8; 4];
    stream.read_exact(&mut head)?;
    if head[0] != 5 || head[1] != 0 {
        bail!("mihomo socks connect rejected: {head:?}");
    }
    match head[3] {
        1 => {
            let mut rest = [0u8; 6];
            stream.read_exact(&mut rest)?;
        }
        3 => {
            let mut len = [0u8; 1];
            stream.read_exact(&mut len)?;
            let mut rest = vec![0u8; len[0] as usize + 2];
            stream.read_exact(&mut rest)?;
        }
        4 => {
            let mut rest = [0u8; 18];
            stream.read_exact(&mut rest)?;
        }
        x => bail!("mihomo socks response has invalid atyp {x}"),
    }
    stream.set_read_timeout(None)?;
    stream.set_write_timeout(None)?;
    stream.set_nonblocking(true)?;
    Ok(stream)
}

fn dns_over_tcp_via_mihomo(mihomo_port: u16, query: &[u8]) -> Result<Vec<u8>> {
    if query.len() > u16::MAX as usize {
        bail!("DNS query too large");
    }
    let mut stream = connect_via_mihomo(mihomo_port, "1.1.1.1", 53)?;
    stream.set_nonblocking(false)?;
    stream.set_read_timeout(Some(StdDuration::from_secs(5)))?;
    stream.set_write_timeout(Some(StdDuration::from_secs(5)))?;
    let len = (query.len() as u16).to_be_bytes();
    stream.write_all(&len)?;
    stream.write_all(query)?;
    let mut response_len = [0u8; 2];
    stream.read_exact(&mut response_len)?;
    let len = u16::from_be_bytes(response_len) as usize;
    if len == 0 || len > 4096 {
        bail!("invalid DNS TCP response length {len}");
    }
    let mut answer = vec![0u8; len];
    stream.read_exact(&mut answer)?;
    Ok(answer)
}

fn log_line(path: &PathBuf, line: &str) -> Result<()> {
    let mut file = OpenOptions::new().create(true).append(true).open(path)?;
    writeln!(file, "{} {}", chronoless_timestamp(), line)?;
    Ok(())
}

fn chronoless_timestamp() -> String {
    format!("{:?}", StdInstant::now())
}

fn set_nonblocking(fd: RawFd, nonblocking: bool) -> Result<()> {
    let flags = unsafe { libc::fcntl(fd, libc::F_GETFL) };
    if flags < 0 {
        return Err(std::io::Error::last_os_error()).context("fcntl F_GETFL");
    }
    let new_flags = if nonblocking { flags | libc::O_NONBLOCK } else { flags & !libc::O_NONBLOCK };
    if unsafe { libc::fcntl(fd, libc::F_SETFL, new_flags) } < 0 {
        return Err(std::io::Error::last_os_error()).context("fcntl F_SETFL");
    }
    Ok(())
}

struct UnixDgramDevice {
    fd: RawFd,
    stats: Arc<Mutex<NetstackStats>>,
}

struct UnixRxToken {
    frame: Vec<u8>,
    stats: Arc<Mutex<NetstackStats>>,
}

struct UnixTxToken {
    fd: RawFd,
    stats: Arc<Mutex<NetstackStats>>,
}

impl Device for UnixDgramDevice {
    type RxToken<'a> = UnixRxToken;
    type TxToken<'a> = UnixTxToken;

    fn receive(&mut self, _timestamp: Instant) -> Option<(Self::RxToken<'_>, Self::TxToken<'_>)> {
        let mut frame = vec![0u8; 2048];
        let n = unsafe {
            libc::recv(
                self.fd,
                frame.as_mut_ptr() as *mut libc::c_void,
                frame.len(),
                0,
            )
        };
        if n <= 0 {
            return None;
        }
        frame.truncate(n as usize);
        self.stats.lock().unwrap().rx_frames += 1;
        Some((
            UnixRxToken {
                frame,
                stats: self.stats.clone(),
            },
            UnixTxToken {
                fd: self.fd,
                stats: self.stats.clone(),
            },
        ))
    }

    fn transmit(&mut self, _timestamp: Instant) -> Option<Self::TxToken<'_>> {
        Some(UnixTxToken {
            fd: self.fd,
            stats: self.stats.clone(),
        })
    }

    fn capabilities(&self) -> DeviceCapabilities {
        let mut caps = DeviceCapabilities::default();
        caps.medium = Medium::Ethernet;
        // smoltcp counts the Ethernet header in this value; VZ's MTU is IP-layer.
        caps.max_transmission_unit = 1514;
        caps
    }
}

impl smoltcp::phy::RxToken for UnixRxToken {
    fn consume<R, F>(self, f: F) -> R
    where
        F: FnOnce(&[u8]) -> R,
    {
        inspect_frame_for_foreign_ipv4(&self.frame, &self.stats);
        f(&self.frame)
    }
}

impl smoltcp::phy::TxToken for UnixTxToken {
    fn consume<R, F>(self, len: usize, f: F) -> R
    where
        F: FnOnce(&mut [u8]) -> R,
    {
        let mut buf = vec![0u8; len];
        let result = f(&mut buf);
        let n = unsafe {
            libc::send(
                self.fd,
                buf.as_ptr() as *const libc::c_void,
                buf.len(),
                0,
            )
        };
        if n == buf.len() as isize {
            self.stats.lock().unwrap().tx_frames += 1;
        }
        result
    }
}

fn inspect_frame_for_foreign_ipv4(frame: &[u8], stats: &Arc<Mutex<NetstackStats>>) {
    if frame.len() < 14 + 20 {
        return;
    }
    let ethertype = u16::from_be_bytes([frame[12], frame[13]]);
    if ethertype != 0x0800 {
        return;
    }
    let ihl = ((frame[14] & 0x0f) as usize) * 4;
    if frame.len() < 14 + ihl {
        return;
    }
    let proto = frame[14 + 9];
    let dst = &frame[14 + 16..14 + 20];
    if dst == [10, 20, 30, 1] {
        return;
    }
    let len = u16::from_be_bytes([frame[14 + 2], frame[14 + 3]]) as u64;
    let mut guard = stats.lock().unwrap();
    guard.foreign_ipv4_frames += 1;
    if proto == 6 {
        guard.foreign_tcp_bytes += len;
    } else if proto == 17 {
        guard.foreign_udp_bytes += len;
    }
}
