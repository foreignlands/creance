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

/// Runtime network topology selected for one boot. This is a boot-time
/// contract, not a static backend capability: provisioning may temporarily
/// use NAT while the normal runtime target is no upstream NIC.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RuntimeNetworkMode {
    /// Backend/user-mode NAT is present for compatibility or provisioning.
    Nat,
    /// No upstream guest NIC is present; control and egress must use owned
    /// non-IP channels plus the guest TUN/wire.
    None,
}

impl RuntimeNetworkMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Nat => "nat",
            Self::None => "none",
        }
    }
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
}
