//! Control-plane transport selection for guest ssh sessions.
//!
//! ssh remains the authentication and session protocol. The transport below it
//! is deliberately small and replaceable: IP host forwarding today, AF_VSOCK
//! stdio when explicitly enabled for a provisioned QEMU instance.

/// Environment switch for the experimental transport. `vsock` is opt-in;
/// omitting the variable preserves the production IP host-forwarding path.
pub const CONTROL_TRANSPORT_ENV: &str = "CREANCE_CONTROL_TRANSPORT";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ControlTransport {
    Ip,
    Vsock,
}

impl ControlTransport {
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
