use std::fs::File;
use std::io::{Read, Write};
use std::os::fd::{FromRawFd, RawFd};
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use anyhow::{anyhow, bail, Context, Result};
use block2::RcBlock;
use dispatch2::DispatchQueue;
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{NSObject, ProtocolObject};
use objc2::{define_class, msg_send, ClassType, DefinedClass};
use objc2_foundation::{NSArray, NSData, NSError, NSFileHandle, NSObjectProtocol, NSString, NSURL};
use objc2_virtualization::{
    VZDiskImageStorageDeviceAttachment, VZEFIBootLoader, VZEFIVariableStore,
    VZEFIVariableStoreInitializationOptions, VZFileHandleNetworkDeviceAttachment,
    VZFileHandleSerialPortAttachment, VZGenericMachineIdentifier, VZGenericPlatformConfiguration,
    VZMACAddress, VZNATNetworkDeviceAttachment, VZNetworkDeviceConfiguration,
    VZSerialPortAttachment, VZSerialPortConfiguration,
    VZSocketDeviceConfiguration, VZStorageDeviceAttachment, VZStorageDeviceConfiguration,
    VZVirtioBlockDeviceConfiguration, VZVirtioConsoleDeviceSerialPortConfiguration,
    VZVirtioEntropyDeviceConfiguration, VZEntropyDeviceConfiguration,
    VZVirtioNetworkDeviceConfiguration, VZVirtioSocketConnection, VZVirtioSocketDevice,
    VZVirtioSocketDeviceConfiguration, VZVirtioSocketListener, VZVirtioSocketListenerDelegate,
    VZVirtualMachine, VZVirtualMachineConfiguration,
};

use crate::netstack::{run_netstack, NetstackConfig, NetstackStats};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkMode {
    Nat,
    HostHeld,
}

#[derive(Clone, Debug)]
pub struct BootOptions {
    pub disk: PathBuf,
    pub seed: PathBuf,
    pub work_dir: PathBuf,
    pub network_mode: NetworkMode,
    pub guest_mac: String,
    pub host_mac: [u8; 6],
    pub guest_ip: [u8; 4],
    pub gateway_ip: [u8; 4],
    pub mihomo_port: u16,
    pub duration_secs: u64,
    pub cpus: usize,
    pub memory_mib: u64,
    pub vsock_port: u32,
    pub console_log: PathBuf,
    pub net_log: PathBuf,
}

pub struct BootReport {
    pub start_latency: Duration,
    pub vm_started_at: Instant,
    pub net_stats: Option<Arc<Mutex<NetstackStats>>>,
}

pub fn run_boot(opts: BootOptions) -> Result<BootReport> {
    let started = Instant::now();
    std::fs::create_dir_all(&opts.work_dir)?;

    let mut host_net_fd: Option<RawFd> = None;
    let net_stats = if opts.network_mode == NetworkMode::HostHeld {
        Some(Arc::new(Mutex::new(NetstackStats::default())))
    } else {
        None
    };

    let vm_config = build_vm_config(&opts, &mut host_net_fd)
        .context("build Virtualization.framework configuration")?;
    let validation: Result<(), Retained<NSError>> = unsafe { vm_config.validateWithError() };
    if let Err(err) = validation {
        bail!("configuration validation failed: {}", err.localizedDescription());
    }

    if let (Some(fd), Some(stats)) = (host_net_fd, net_stats.clone()) {
        let net_cfg = NetstackConfig {
            fd,
            host_mac: opts.host_mac,
            gateway_ip: opts.gateway_ip,
            mihomo_port: opts.mihomo_port,
            log_path: opts.net_log.clone(),
            stats: stats.clone(),
            stop: Arc::new(AtomicBool::new(false)),
        };
        std::thread::Builder::new()
            .name("vz-spike-netstack".into())
            .spawn(move || {
                if let Err(e) = run_netstack(net_cfg) {
                    eprintln!("netstack fatal: {e:#}");
                }
            })?;
    }

    let listener_pair = VsockListenerState::new();
    let listener_delegate = VsockAcceptDelegate::new(listener_pair.slot.clone(), listener_pair.cond.clone());
    let listener = unsafe { VZVirtioSocketListener::new() };
    unsafe { listener.setDelegate(Some(ProtocolObject::from_ref(&*listener_delegate))) };

    let vm_queue: &'static DispatchQueue = DispatchQueue::main();
    let allocated: Allocated<VZVirtualMachine> = unsafe { msg_send![VZVirtualMachine::class(), alloc] };
    let vm = unsafe { VZVirtualMachine::initWithConfiguration_queue(allocated, &vm_config, vm_queue) };

    let (tx, rx) = std::sync::mpsc::channel::<usize>();
    let vm_addr: usize = std::ptr::addr_of!(*vm) as usize;
    vm_queue.exec_async(move || {
        let vm = unsafe { &*(vm_addr as *const VZVirtualMachine) };
        let block = RcBlock::new(move |err: *mut NSError| {
            let _ = tx.send(err as usize);
        });
        unsafe { vm.startWithCompletionHandler(&block) };
    });
    let err_addr = rx
        .recv_timeout(Duration::from_secs(30))
        .map_err(|e| anyhow!("startWithCompletionHandler timed out: {e}"))?;
    if err_addr != 0 {
        let err = unsafe { Retained::retain(err_addr as *mut NSError) };
        if let Some(err) = err {
            bail!("startWithCompletionHandler failed: {}", err.localizedDescription());
        }
        bail!("startWithCompletionHandler failed with non-null error that could not be retained");
    }
    let start_latency = started.elapsed();
    eprintln!("VZSPIKE_VM_STARTED latency_ms={}", start_latency.as_millis());

    install_vsock_listener(&vm, &listener, opts.vsock_port)?;

    let booted_at = Instant::now();
    let mut held_connections: Vec<Retained<VZVirtioSocketConnection>> = Vec::new();
    loop {
        let guard = listener_pair.slot.lock().expect("vsock slot lock poisoned");
        let wait = if opts.duration_secs > 0 {
            Duration::from_millis(250)
        } else {
            Duration::from_millis(1000)
        };
        let (mut guard, _) = listener_pair
            .cond
            .wait_timeout(guard, wait)
            .expect("vsock condvar poisoned");
        if let Some(conn) = guard.take() {
            let fd = unsafe { conn.fileDescriptor() };
            eprintln!("VZSPIKE_VSOCK_ACCEPTED fd={fd}");
            if fd >= 0 {
                let echo_fd = unsafe { libc::dup(fd) };
                if echo_fd >= 0 {
                    std::thread::Builder::new()
                        .name("vz-vsock-echo".into())
                        .spawn(move || echo_vsock_fd(echo_fd))?;
                }
            }
            held_connections.push(conn);
        }
        drop(guard);
        if opts.duration_secs > 0 && booted_at.elapsed() >= Duration::from_secs(opts.duration_secs) {
            break;
        }
    }

    Ok(BootReport {
        start_latency,
        vm_started_at: started,
        net_stats,
    })
}

fn echo_vsock_fd(fd: RawFd) {
    let mut file = unsafe { File::from_raw_fd(fd) };
    let mut buf = [0u8; 8192];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => {
                if file.write_all(&buf[..n]).is_err() {
                    break;
                }
                eprintln!("VZSPIKE_VSOCK_ECHOED bytes={n}");
            }
            Err(_) => break,
        }
    }
}

fn install_vsock_listener(
    vm: &VZVirtualMachine,
    listener: &VZVirtioSocketListener,
    port: u32,
) -> Result<()> {
    let devices = unsafe { vm.socketDevices() };
    let first = devices
        .firstObject()
        .ok_or_else(|| anyhow!("VM has no socket devices after start"))?;
    let device = first
        .downcast::<VZVirtioSocketDevice>()
        .map_err(|_| anyhow!("runtime socket device is not VZVirtioSocketDevice"))?;
    let (tx, rx) = std::sync::mpsc::channel::<()>();
    let listener_addr = std::ptr::addr_of!(*listener) as usize;
    let device_addr = std::ptr::addr_of!(*device) as usize;
    DispatchQueue::main().exec_async(move || {
        let listener = unsafe { &*(listener_addr as *const VZVirtioSocketListener) };
        let device = unsafe { &*(device_addr as *const VZVirtioSocketDevice) };
        unsafe { device.setSocketListener_forPort(listener, port) };
        let _ = tx.send(());
    });
    rx.recv_timeout(Duration::from_secs(3))
        .map_err(|e| anyhow!("setSocketListener_forPort timed out: {e}"))?;
    eprintln!("VZSPIKE_VSOCK_LISTENING port={port}");
    Ok(())
}

fn build_vm_config(opts: &BootOptions, host_net_fd: &mut Option<RawFd>) -> Result<Retained<VZVirtualMachineConfiguration>> {
    let efi_store = load_or_create_efi_store(&opts.work_dir.join("efi-variable-store.bin"))?;
    let allocated_efi: Allocated<VZEFIBootLoader> = unsafe { msg_send![VZEFIBootLoader::class(), alloc] };
    let boot_loader = unsafe { VZEFIBootLoader::init(allocated_efi) };
    unsafe { boot_loader.setVariableStore(Some(&efi_store)) };

    let platform = unsafe { VZGenericPlatformConfiguration::new() };
    let machine_id = load_or_create_machine_identifier(&opts.work_dir.join("machine-id.bin"))?;
    unsafe { platform.setMachineIdentifier(&machine_id) };

    let config = unsafe { VZVirtualMachineConfiguration::new() };
    unsafe { config.setBootLoader(Some(&boot_loader)) };
    unsafe { config.setPlatform(&platform) };
    unsafe { config.setCPUCount(opts.cpus) };
    unsafe { config.setMemorySize(opts.memory_mib * 1024 * 1024) };

    configure_storage(&config, opts)?;
    configure_network(&config, opts, host_net_fd)?;
    configure_console(&config, opts)?;
    configure_entropy(&config)?;
    configure_vsock(&config)?;
    Ok(config)
}

fn configure_entropy(config: &VZVirtualMachineConfiguration) -> Result<()> {
    let entropy = unsafe { VZVirtioEntropyDeviceConfiguration::new() };
    let entropy_super: Retained<VZEntropyDeviceConfiguration> = Retained::into_super(entropy);
    let array: Retained<NSArray<VZEntropyDeviceConfiguration>> = NSArray::from_retained_slice(&[entropy_super]);
    unsafe { config.setEntropyDevices(&array) };
    Ok(())
}

fn configure_vsock(config: &VZVirtualMachineConfiguration) -> Result<()> {
    let allocated: Allocated<VZVirtioSocketDeviceConfiguration> =
        unsafe { msg_send![VZVirtioSocketDeviceConfiguration::class(), alloc] };
    let sock = unsafe { VZVirtioSocketDeviceConfiguration::init(allocated) };
    let sock_super: Retained<VZSocketDeviceConfiguration> = Retained::into_super(sock);
    let array: Retained<NSArray<VZSocketDeviceConfiguration>> = NSArray::from_retained_slice(&[sock_super]);
    unsafe { config.setSocketDevices(&array) };
    Ok(())
}

fn configure_storage(config: &VZVirtualMachineConfiguration, opts: &BootOptions) -> Result<()> {
    let mut devices: Vec<Retained<VZStorageDeviceConfiguration>> = Vec::new();
    for (path, read_only) in [(&opts.disk, false), (&opts.seed, true)] {
        let url = nsurl_for_path(path);
        let allocated_att: Allocated<VZDiskImageStorageDeviceAttachment> =
            unsafe { msg_send![VZDiskImageStorageDeviceAttachment::class(), alloc] };
        let attachment = unsafe {
            VZDiskImageStorageDeviceAttachment::initWithURL_readOnly_error(
                allocated_att,
                &url,
                read_only,
            )
        }
        .map_err(|e| anyhow!("open disk attachment {}: {}", path.display(), e.localizedDescription()))?;
        let attachment_super: Retained<VZStorageDeviceAttachment> = Retained::into_super(attachment);
        let allocated_dev: Allocated<VZVirtioBlockDeviceConfiguration> =
            unsafe { msg_send![VZVirtioBlockDeviceConfiguration::class(), alloc] };
        let device = unsafe { VZVirtioBlockDeviceConfiguration::initWithAttachment(allocated_dev, &attachment_super) };
        devices.push(Retained::into_super(device));
    }
    let array: Retained<NSArray<VZStorageDeviceConfiguration>> = NSArray::from_retained_slice(&devices);
    unsafe { config.setStorageDevices(&array) };
    Ok(())
}

fn configure_network(
    config: &VZVirtualMachineConfiguration,
    opts: &BootOptions,
    host_net_fd: &mut Option<RawFd>,
) -> Result<()> {
    let allocated_net: Allocated<VZVirtioNetworkDeviceConfiguration> =
        unsafe { msg_send![VZVirtioNetworkDeviceConfiguration::class(), alloc] };
    let net_device = unsafe { VZVirtioNetworkDeviceConfiguration::init(allocated_net) };

    let mac_str = NSString::from_str(&opts.guest_mac);
    let allocated_mac: Allocated<VZMACAddress> = unsafe { msg_send![VZMACAddress::class(), alloc] };
    let mac = unsafe { VZMACAddress::initWithString(allocated_mac, &mac_str) }
        .ok_or_else(|| anyhow!("invalid guest MAC {}", opts.guest_mac))?;
    unsafe { net_device.setMACAddress(&mac) };

    match opts.network_mode {
        NetworkMode::Nat => {
            let nat = unsafe { VZNATNetworkDeviceAttachment::new() };
            let nat_super: Retained<objc2_virtualization::VZNetworkDeviceAttachment> = Retained::into_super(nat);
            unsafe { net_device.setAttachment(Some(&nat_super)) };
        }
        NetworkMode::HostHeld => {
            let mut fds = [0 as RawFd; 2];
            let rc = unsafe { libc::socketpair(libc::AF_UNIX, libc::SOCK_DGRAM, 0, fds.as_mut_ptr()) };
            if rc != 0 {
                return Err(std::io::Error::last_os_error()).context("socketpair(AF_UNIX, SOCK_DGRAM)");
            }
            for fd in fds {
                set_sockbuf(fd, 4 * 1024 * 1024, 1024 * 1024)?;
            }
            let allocated_fh: Allocated<NSFileHandle> = unsafe { msg_send![NSFileHandle::class(), alloc] };
            let vm_handle = unsafe {
                NSFileHandle::initWithFileDescriptor_closeOnDealloc(allocated_fh, fds[1], true)
            };
            let allocated_att: Allocated<VZFileHandleNetworkDeviceAttachment> =
                unsafe { msg_send![VZFileHandleNetworkDeviceAttachment::class(), alloc] };
            let attachment = unsafe {
                VZFileHandleNetworkDeviceAttachment::initWithFileHandle(allocated_att, &vm_handle)
            };
            unsafe { attachment.setMaximumTransmissionUnit(1500) };
            let attachment_super: Retained<objc2_virtualization::VZNetworkDeviceAttachment> =
                Retained::into_super(attachment);
            unsafe { net_device.setAttachment(Some(&attachment_super)) };
            *host_net_fd = Some(fds[0]);
        }
    }

    let net_super: Retained<VZNetworkDeviceConfiguration> = Retained::into_super(net_device);
    let array: Retained<NSArray<VZNetworkDeviceConfiguration>> = NSArray::from_retained_slice(&[net_super]);
    unsafe { config.setNetworkDevices(&array) };
    Ok(())
}

fn configure_console(config: &VZVirtualMachineConfiguration, opts: &BootOptions) -> Result<()> {
    let mut input_pipe = [0 as RawFd; 2];
    let mut output_pipe = [0 as RawFd; 2];
    if unsafe { libc::pipe(input_pipe.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error()).context("pipe input");
    }
    if unsafe { libc::pipe(output_pipe.as_mut_ptr()) } != 0 {
        return Err(std::io::Error::last_os_error()).context("pipe output");
    }

    let input_read_handle = nsfilehandle_from_fd(input_pipe[0], true);
    let output_write_handle = nsfilehandle_from_fd(output_pipe[1], true);
    let allocated_att: Allocated<VZFileHandleSerialPortAttachment> =
        unsafe { msg_send![VZFileHandleSerialPortAttachment::class(), alloc] };
    let attachment = unsafe {
        VZFileHandleSerialPortAttachment::initWithFileHandleForReading_fileHandleForWriting(
            allocated_att,
            Some(&*input_read_handle),
            Some(&*output_write_handle),
        )
    };
    let attachment_super: Retained<VZSerialPortAttachment> = Retained::into_super(attachment);

    let allocated_port: Allocated<VZVirtioConsoleDeviceSerialPortConfiguration> =
        unsafe { msg_send![VZVirtioConsoleDeviceSerialPortConfiguration::class(), alloc] };
    let port = unsafe { VZVirtioConsoleDeviceSerialPortConfiguration::init(allocated_port) };
    unsafe { port.setAttachment(Some(&attachment_super)) };
    let port_super: Retained<VZSerialPortConfiguration> = Retained::into_super(port);
    let array: Retained<NSArray<VZSerialPortConfiguration>> = NSArray::from_retained_slice(&[port_super]);
    unsafe { config.setSerialPorts(&array) };

    spawn_console_pumps(input_pipe[1], output_pipe[0], opts.console_log.clone());
    Ok(())
}

fn spawn_console_pumps(input_write_fd: RawFd, output_read_fd: RawFd, log_path: PathBuf) {
    std::thread::Builder::new()
        .name("vz-console-stdin".into())
        .spawn(move || {
            let mut stdin = std::io::stdin();
            let mut out = unsafe { File::from_raw_fd(input_write_fd) };
            let mut buf = [0u8; 1024];
            loop {
                match stdin.read(&mut buf) {
                    Ok(0) => return,
                    Ok(n) => {
                        if out.write_all(&buf[..n]).is_err() {
                            return;
                        }
                    }
                    Err(_) => return,
                }
            }
        })
        .expect("spawn console stdin pump");

    std::thread::Builder::new()
        .name("vz-console-output".into())
        .spawn(move || {
            let mut input = unsafe { File::from_raw_fd(output_read_fd) };
            let mut log = File::create(&log_path).expect("create console log");
            let mut stdout = std::io::stdout();
            let mut buf = [0u8; 4096];
            loop {
                match input.read(&mut buf) {
                    Ok(0) => return,
                    Ok(n) => {
                        let _ = stdout.write_all(&buf[..n]);
                        let _ = stdout.flush();
                        let _ = log.write_all(&buf[..n]);
                        let _ = log.flush();
                    }
                    Err(_) => return,
                }
            }
        })
        .expect("spawn console output pump");
}

fn load_or_create_efi_store(path: &Path) -> Result<Retained<VZEFIVariableStore>> {
    let url = nsurl_for_path(path);
    let allocated: Allocated<VZEFIVariableStore> = unsafe { msg_send![VZEFIVariableStore::class(), alloc] };
    if path.exists() {
        return Ok(unsafe { VZEFIVariableStore::initWithURL(allocated, &url) });
    }
    let store = unsafe {
        VZEFIVariableStore::initCreatingVariableStoreAtURL_options_error(
            allocated,
            &url,
            VZEFIVariableStoreInitializationOptions::empty(),
        )
    }
    .map_err(|e| anyhow!("create EFI variable store {}: {}", path.display(), e.localizedDescription()))?;
    Ok(store)
}

fn load_or_create_machine_identifier(path: &Path) -> Result<Retained<VZGenericMachineIdentifier>> {
    if path.exists() {
        let ns_path = NSString::from_str(&path.to_string_lossy());
        if let Some(data) = unsafe { NSData::dataWithContentsOfFile(&ns_path) } {
            let allocated: Allocated<VZGenericMachineIdentifier> =
                unsafe { msg_send![VZGenericMachineIdentifier::class(), alloc] };
            if let Some(id) = unsafe { VZGenericMachineIdentifier::initWithDataRepresentation(allocated, &data) } {
                return Ok(id);
            }
        }
        eprintln!("warning: invalid machine identifier file; generating a new one");
    }
    let allocated: Allocated<VZGenericMachineIdentifier> =
        unsafe { msg_send![VZGenericMachineIdentifier::class(), alloc] };
    let id = unsafe { VZGenericMachineIdentifier::init(allocated) };
    let data = unsafe { id.dataRepresentation() };
    let url = nsurl_for_path(path);
    if !unsafe { data.writeToURL_atomically(&url, true) } {
        eprintln!("warning: failed to persist machine identifier at {}", path.display());
    }
    Ok(id)
}

fn nsurl_for_path(path: &Path) -> Retained<NSURL> {
    NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
}

fn nsfilehandle_from_fd(fd: RawFd, close_on_dealloc: bool) -> Retained<NSFileHandle> {
    let allocated: Allocated<NSFileHandle> = unsafe { msg_send![NSFileHandle::class(), alloc] };
    unsafe { NSFileHandle::initWithFileDescriptor_closeOnDealloc(allocated, fd, close_on_dealloc) }
}

fn set_sockbuf(fd: RawFd, rcvbuf: libc::c_int, sndbuf: libc::c_int) -> Result<()> {
    for (opt, value) in [(libc::SO_RCVBUF, rcvbuf), (libc::SO_SNDBUF, sndbuf)] {
        let rc = unsafe {
            libc::setsockopt(
                fd,
                libc::SOL_SOCKET,
                opt,
                &value as *const _ as *const libc::c_void,
                std::mem::size_of_val(&value) as libc::socklen_t,
            )
        };
        if rc != 0 {
            return Err(std::io::Error::last_os_error()).context("setsockopt socket buffer");
        }
    }
    Ok(())
}

struct VsockListenerState {
    slot: Arc<Mutex<Option<Retained<VZVirtioSocketConnection>>>>,
    cond: Arc<Condvar>,
}

impl VsockListenerState {
    fn new() -> Self {
        Self {
            slot: Arc::new(Mutex::new(None)),
            cond: Arc::new(Condvar::new()),
        }
    }
}

#[derive(Default)]
struct DelegateIvars {
    conn_slot: Option<Arc<Mutex<Option<Retained<VZVirtioSocketConnection>>>>>,
    conn_cond: Option<Arc<Condvar>>,
}

define_class!(
    #[unsafe(super = NSObject)]
    #[name = "VzSpikeVsockAcceptDelegate"]
    #[ivars = DelegateIvars]
    struct VsockAcceptDelegate;

    unsafe impl NSObjectProtocol for VsockAcceptDelegate {}

    unsafe impl VZVirtioSocketListenerDelegate for VsockAcceptDelegate {
        #[unsafe(method(listener:shouldAcceptNewConnection:fromSocketDevice:))]
        unsafe fn listener_should_accept_new_connection_from_socket_device(
            &self,
            _listener: &VZVirtioSocketListener,
            connection: &VZVirtioSocketConnection,
            _socket_device: &VZVirtioSocketDevice,
        ) -> bool {
            let ivars = self.ivars();
            if let (Some(slot), Some(cond)) = (&ivars.conn_slot, &ivars.conn_cond) {
                let mut guard = slot.lock().expect("vsock slot lock poisoned");
                let conn_ptr = connection as *const _ as *mut VZVirtioSocketConnection;
                *guard = unsafe { Retained::retain(conn_ptr) };
                drop(guard);
                cond.notify_all();
                true
            } else {
                false
            }
        }
    }
);

impl VsockAcceptDelegate {
    fn new(
        conn_slot: Arc<Mutex<Option<Retained<VZVirtioSocketConnection>>>>,
        conn_cond: Arc<Condvar>,
    ) -> Retained<Self> {
        let allocated: Allocated<Self> = unsafe { msg_send![Self::class(), alloc] };
        let this = allocated.set_ivars(DelegateIvars {
            conn_slot: Some(conn_slot),
            conn_cond: Some(conn_cond),
        });
        unsafe { msg_send![super(this), init] }
    }
}
