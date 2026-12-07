//! Backend capability descriptors for the future `VmRuntime` split.
//!
//! These descriptors are deliberately honest about what creance controls,
//! not what the underlying backend can theoretically do. Lima may use vsock
//! internally, for example, but until creance owns that channel it is not a
//! runtime capability exposed to the product layer.

/// VM backend family.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum BackendKind {
    LimaVz,
    VzNative,
    QemuKvm,
    QemuMicrovm,
    CloudHypervisor,
    Firecracker,
}

impl BackendKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::LimaVz => "lima-vz",
            Self::VzNative => "vz-native",
            Self::QemuKvm => "qemu-kvm",
            Self::QemuMicrovm => "qemu-microvm",
            Self::CloudHypervisor => "cloud-hypervisor",
            Self::Firecracker => "firecracker",
        }
    }
}

/// Who owns the guest network path.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetworkOwnership {
    /// Backend-owned networking (for example Lima/gvproxy): creance cannot
    /// prove the frame path from first principles.
    BackendManaged,
    /// creance holds the guest NIC endpoint in the host process.
    HostHeldEndpoint,
    /// User-mode NAT managed by the VM backend but configured by creance.
    UserModeNat,
    /// Runtime state has no upstream guest NIC; application egress uses the
    /// guest TUN plus a host-controlled wire instead. Stronger than holding
    /// a NIC endpoint because there is no raw IP device to misuse.
    NoRuntimeNetwork,
}

impl NetworkOwnership {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::BackendManaged => "backend-managed",
            Self::HostHeldEndpoint => "host-held-endpoint",
            Self::UserModeNat => "user-mode-nat",
            Self::NoRuntimeNetwork => "no-runtime-network",
        }
    }
}

/// Legacy experimental env override for the runtime network shape. The
/// persistent config field is the product surface; this remains only so
/// existing diagnostic/recovery instructions can force a temporary shape.
pub const RUNTIME_NETWORK_ENV: &str = "CREANCE_QEMU_RUNTIME_NETWORK";

/// Runtime network topology selected for one boot. This is a boot-time
/// contract, not a static backend capability: provisioning may temporarily
/// use NAT while the normal runtime target is no upstream NIC.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RuntimeNetworkMode {
    /// Backend/user-mode NAT is present for compatibility or provisioning.
    #[default]
    Nat,
    /// No upstream guest NIC is present; control and egress must use owned
    /// non-IP channels plus the guest TUN/wire.
    None,
}

impl RuntimeNetworkMode {
    pub fn is_default(&self) -> bool {
        *self == Self::Nat
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nat => "nat",
            Self::None => "none",
        }
    }
}

pub fn parse_network_mode(
    requested: Option<&str>,
    source: &str,
) -> Result<RuntimeNetworkMode, String> {
    match requested.map(str::trim).filter(|v| !v.is_empty()) {
        None | Some("nat") => Ok(RuntimeNetworkMode::Nat),
        Some("none") => Ok(RuntimeNetworkMode::None),
        Some(other) => Err(format!("{source} 只支持 nat/none，当前为 {other}")),
    }
}

/// One fully resolved boot intent. Persistent profile configuration is the
/// normal source; the experimental environment variables remain explicit
/// debug overrides so existing recovery instructions keep working.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BootRuntimeIntent {
    pub network: RuntimeNetworkMode,
    pub control: crate::control::ControlTransport,
    pub network_from_env: bool,
    pub control_from_env: bool,
}

impl BootRuntimeIntent {
    pub fn production() -> Self {
        Self {
            network: RuntimeNetworkMode::Nat,
            control: crate::control::ControlTransport::Ip,
            network_from_env: false,
            control_from_env: false,
        }
    }
}

pub fn validate_boot_intent_shape(
    network: RuntimeNetworkMode,
    control: crate::control::ControlTransport,
) -> Result<(), String> {
    if network == RuntimeNetworkMode::None && control != crate::control::ControlTransport::Vsock {
        return Err(
            "runtime_network=none 要求 control_transport=vsock；否则无网卡启动后 ssh 控制面不存在"
                .to_owned(),
        );
    }
    Ok(())
}

fn resolve_boot_intent_with(
    config: &crate::config::Config,
    network_override: Option<&str>,
    control_override: Option<&str>,
) -> Result<BootRuntimeIntent, String> {
    let mut network = config.runtime_network;
    let mut network_from_env = false;
    if let Some(raw) = network_override.filter(|raw| !raw.trim().is_empty()) {
        network = parse_network_mode(Some(raw), RUNTIME_NETWORK_ENV)?;
        network_from_env = true;
    }

    let mut control = config.control_transport;
    let mut control_from_env = false;
    if let Some(raw) = control_override.filter(|raw| !raw.trim().is_empty()) {
        control = crate::control::parse_control_transport(Some(raw))?;
        control_from_env = true;
    }

    validate_boot_intent_shape(network, control)?;
    Ok(BootRuntimeIntent {
        network,
        control,
        network_from_env,
        control_from_env,
    })
}

pub fn resolve_boot_intent(config: &crate::config::Config) -> Result<BootRuntimeIntent, String> {
    #[cfg(target_os = "linux")]
    let network_override = std::env::var(RUNTIME_NETWORK_ENV).ok();
    #[cfg(not(target_os = "linux"))]
    let network_override: Option<String> = None;
    let control_override = std::env::var(crate::control::CONTROL_TRANSPORT_ENV).ok();
    resolve_boot_intent_with(
        config,
        network_override.as_deref(),
        control_override.as_deref(),
    )
}

/// Control/evidence channels actually owned by creance today.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlChannel {
    Ssh,
    Vsock,
    Serial,
}

impl ControlChannel {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ssh => "ssh",
            Self::Vsock => "vsock",
            Self::Serial => "serial",
        }
    }
}

/// Boot-time contract recorded by the backend that actually spawned the VM.
/// Environment variables are intentionally not consulted at status time: the
/// process serving `/api/status` may have a different environment from the
/// process that booted the VM.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct BootContract {
    pub version: u32,
    pub backend: String,
    pub network_mode: String,
    pub control_transport: String,
    pub pid: i32,
    pub started: String,
    pub recorded_at: u64,
}

pub fn boot_contract_path(instance_dir: &str) -> String {
    crate::paths::join(instance_dir, "boot-contract.json")
}

pub fn write_boot_contract(instance_dir: &str, contract: &BootContract) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(contract).map_err(|e| e.to_string())?;
    crate::write_private_atomic(&boot_contract_path(instance_dir), &bytes)
}

pub fn load_boot_contract(instance_dir: &str) -> Option<BootContract> {
    let raw = std::fs::read(boot_contract_path(instance_dir)).ok()?;
    let contract: BootContract = serde_json::from_slice(&raw).ok()?;
    let valid = contract.version == 1
        && !contract.backend.trim().is_empty()
        && matches!(contract.network_mode.as_str(), "nat" | "none")
        && matches!(contract.control_transport.as_str(), "ip" | "vsock")
        && contract.pid > 0
        && !contract.started.is_empty();
    valid.then_some(contract)
}

/// Boot contract only when it is bound to the live qemu pid/start token.
/// A file left behind by a crash or an older stop path is evidence of
/// nothing and must not steer future ssh transports.
pub fn live_boot_contract(instance_dir: &str) -> Option<BootContract> {
    let contract = load_boot_contract(instance_dir)?;
    let pid_file = crate::paths::join(instance_dir, "qemu.pid");
    let entry = crate::pidfile::load(&pid_file)?;
    (entry.pid == contract.pid
        && entry.started == contract.started
        && crate::pidfile::entry_alive(&entry))
    .then_some(contract)
}

pub fn remove_boot_contract(instance_dir: &str) {
    let _ = std::fs::remove_file(boot_contract_path(instance_dir));
}

fn seal_reboot_decision(
    seal_requested: bool,
    provisioning_proof_written: bool,
    live_contract: Option<&BootContract>,
) -> bool {
    seal_requested
        && (provisioning_proof_written
            || live_contract
                .is_some_and(|contract| contract.network_mode == RuntimeNetworkMode::Nat.as_str()))
}

/// Whether the just-verified boot is only the temporary provisioning shape
/// and must be stopped/rebooted into the requested sealed runtime. This is
/// the backend boundary for the orchestration layer: callers provide the
/// provisioning proof fact, while env/backend interpretation and recovery
/// from a live temporary contract stay inside creance-vm.
pub fn provision_seal_reboot_needed(
    instance_dir: &str,
    provisioning_proof_written: bool,
    requested_network: RuntimeNetworkMode,
) -> bool {
    let seal_requested = requested_network == RuntimeNetworkMode::None;
    let live = live_boot_contract(instance_dir);
    seal_reboot_decision(seal_requested, provisioning_proof_written, live.as_ref())
}

/// Capabilities the product layer may rely on. Absence means unavailable or
/// unverified, never “probably present”.
#[derive(Clone, Debug)]
pub struct RuntimeCapabilities {
    pub network_ownership: NetworkOwnership,
    pub control_channels: Vec<ControlChannel>,
    pub host_held_network: bool,
    pub vsock: bool,
    pub save_restore: bool,
    pub snapshot_clone: bool,
    pub shared_folder: bool,
    pub gui_agent_support: bool,
}

/// Static backend descriptor. Dynamic backend selection comes later; this
/// first step only makes the existing platform truth explicit.
#[derive(Clone, Debug)]
pub struct BackendDescriptor {
    pub kind: BackendKind,
    pub capabilities: RuntimeCapabilities,
}

pub fn current_backend() -> BackendDescriptor {
    #[cfg(target_os = "macos")]
    {
        BackendDescriptor {
            kind: BackendKind::LimaVz,
            capabilities: RuntimeCapabilities {
                network_ownership: NetworkOwnership::BackendManaged,
                control_channels: vec![ControlChannel::Ssh],
                host_held_network: false,
                vsock: false,
                save_restore: false,
                snapshot_clone: false,
                shared_folder: true,
                gui_agent_support: true,
            },
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        BackendDescriptor {
            kind: BackendKind::QemuKvm,
            capabilities: RuntimeCapabilities {
                network_ownership: NetworkOwnership::UserModeNat,
                control_channels: vec![ControlChannel::Ssh],
                host_held_network: false,
                vsock: false,
                save_restore: false,
                snapshot_clone: false,
                shared_folder: true,
                gui_agent_support: true,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn current_backend_matches_supported_platforms() {
        let backend = current_backend();
        if cfg!(target_os = "macos") {
            assert_eq!(backend.kind, BackendKind::LimaVz);
            assert_eq!(
                backend.capabilities.network_ownership,
                NetworkOwnership::BackendManaged
            );
        } else {
            assert_eq!(backend.kind, BackendKind::QemuKvm);
            assert_eq!(
                backend.capabilities.network_ownership,
                NetworkOwnership::UserModeNat
            );
        }
        assert!(!backend.capabilities.host_held_network);
    }

    #[test]
    fn no_runtime_network_is_a_first_class_network_owner() {
        assert_eq!(
            NetworkOwnership::NoRuntimeNetwork.as_str(),
            "no-runtime-network"
        );
    }

    #[test]
    fn runtime_network_mode_is_a_boot_contract() {
        assert_eq!(RuntimeNetworkMode::Nat.as_str(), "nat");
        assert_eq!(RuntimeNetworkMode::None.as_str(), "none");
    }

    #[test]
    fn boot_contract_round_trips_and_rejects_unknown_versions() {
        let dir =
            std::env::temp_dir().join(format!("creance-boot-contract-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let dir = dir.to_string_lossy().into_owned();
        let contract = BootContract {
            version: 1,
            backend: "qemu-kvm".into(),
            network_mode: "none".into(),
            control_transport: "vsock".into(),
            pid: 1,
            started: "token".into(),
            recorded_at: 1,
        };
        write_boot_contract(&dir, &contract).unwrap();
        let loaded = load_boot_contract(&dir).unwrap();
        assert_eq!(loaded.network_mode, "none");
        assert_eq!(loaded.control_transport, "vsock");
        std::fs::write(
            boot_contract_path(&dir),
            br#"{"version":2,"backend":"qemu-kvm","network_mode":"none","control_transport":"vsock","pid":1,"started":"token","recorded_at":1}"#,
        )
        .unwrap();
        assert!(load_boot_contract(&dir).is_none());
        std::fs::write(
            boot_contract_path(&dir),
            br#"{"version":1,"backend":"qemu-kvm","network_mode":"host-open","control_transport":"vsock","pid":1,"started":"token","recorded_at":1}"#,
        )
        .unwrap();
        assert!(load_boot_contract(&dir).is_none());
        remove_boot_contract(&dir);
        assert!(load_boot_contract(&dir).is_none());
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn boot_intent_resolution_combines_config_and_explicit_overrides() {
        let mut cfg = crate::config::default_config();
        let production = resolve_boot_intent_with(&cfg, None, None).unwrap();
        assert_eq!(production, BootRuntimeIntent::production());

        cfg.runtime_network = RuntimeNetworkMode::None;
        cfg.control_transport = crate::control::ControlTransport::Vsock;
        let sealed = resolve_boot_intent_with(&cfg, None, None).unwrap();
        assert_eq!(sealed.network, RuntimeNetworkMode::None);
        assert_eq!(sealed.control, crate::control::ControlTransport::Vsock);
        assert!(!sealed.network_from_env);
        assert!(!sealed.control_from_env);

        let overridden = resolve_boot_intent_with(&cfg, Some("nat"), Some("ip")).unwrap();
        assert_eq!(overridden.network, RuntimeNetworkMode::Nat);
        assert_eq!(overridden.control, crate::control::ControlTransport::Ip);
        assert!(overridden.network_from_env);
        assert!(overridden.control_from_env);

        assert!(resolve_boot_intent_with(&cfg, Some("none"), Some("ip")).is_err());
        assert!(resolve_boot_intent_with(&cfg, Some("off"), None).is_err());
    }

    #[test]
    fn provision_seal_decision_covers_proof_and_recovery_contract() {
        let nat = BootContract {
            version: 1,
            backend: "qemu-kvm".into(),
            network_mode: "nat".into(),
            control_transport: "ip".into(),
            pid: 1,
            started: "token".into(),
            recorded_at: 1,
        };
        let none = BootContract {
            network_mode: "none".into(),
            control_transport: "vsock".into(),
            ..nat.clone()
        };
        assert!(!seal_reboot_decision(false, true, Some(&nat)));
        assert!(seal_reboot_decision(true, true, Some(&nat)));
        assert!(seal_reboot_decision(true, false, Some(&nat)));
        assert!(!seal_reboot_decision(true, false, Some(&none)));
        assert!(!seal_reboot_decision(true, false, None));
    }
}
