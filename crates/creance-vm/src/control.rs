//! Control-plane transport selection for guest ssh sessions.
//!
//! ssh remains the authentication and session protocol. The transport below it
//! is deliberately small and replaceable: IP host forwarding today, AF_VSOCK
//! stdio when explicitly enabled for a provisioned QEMU instance.

/// Explicit debug override for the control transport. The persistent
/// `control_transport` config field is the product surface; this variable only
/// forces a temporary NEW-boot shape for diagnosis/experiments.
pub const CONTROL_TRANSPORT_ENV: &str = "CREANCE_CONTROL_TRANSPORT";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ControlTransport {
    #[default]
    Ip,
    Vsock,
}

impl ControlTransport {
    pub fn is_default(&self) -> bool {
        *self == Self::Ip
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ip => "ip",
            Self::Vsock => "vsock",
        }
    }
}

pub fn parse_control_transport(requested: Option<&str>) -> Result<ControlTransport, String> {
    match requested.map(str::trim).filter(|v| !v.is_empty()) {
        None | Some("ip") => Ok(ControlTransport::Ip),
        Some("vsock") => Ok(ControlTransport::Vsock),
        Some(other) => Err(format!(
            "{CONTROL_TRANSPORT_ENV} 只支持 ip/vsock，当前为 {other}"
        )),
    }
}

pub fn requested_control_transport() -> Result<ControlTransport, String> {
    parse_control_transport(std::env::var(CONTROL_TRANSPORT_ENV).ok().as_deref())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn control_transport_is_explicit_and_defaults_to_ip() {
        assert_eq!(parse_control_transport(None).unwrap(), ControlTransport::Ip);
        assert_eq!(
            parse_control_transport(Some("ip")).unwrap(),
            ControlTransport::Ip
        );
        assert_eq!(
            parse_control_transport(Some("vsock")).unwrap(),
            ControlTransport::Vsock
        );
        assert!(parse_control_transport(Some("auto")).is_err());
    }
}
