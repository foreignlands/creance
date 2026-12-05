//! Device profile derivation (B-class L1): stable physical presentation
//! facts derived from the persona identity. The profile deliberately covers
//! only facts provision can make TRUE (today: X display size). Browser
//! hardware/GPU answers are not forged here — inconsistent JS hooks are a
//! stronger detector than an ordinary Linux VM answer.

/// The browser-visible device persona. Only real, provisioned facts live here:
/// the X display size. Hardware and GPU answers are deliberately NOT forged —
/// a JS lie that a Worker, ordering probe, or capability matrix can contradict
/// is a stronger fingerprint than an ordinary Linux answer.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceProfile {
    pub screen_width: u32,
    pub screen_height: u32,
}

const SCREENS: &[(u32, u32)] = &[(1920, 1080), (1920, 1080), (1366, 768), (2560, 1440)];

impl DeviceProfile {
    /// Derives the display persona from identity material (the guest
    /// username — itself seed-stable). Same material → same machine.
    pub fn derive(identity_material: &str) -> DeviceProfile {
        use sha2::Digest;
        let mut h = sha2::Sha256::new();
        h.update(b"creance-device-v1\x00");
        h.update(identity_material.as_bytes());
        let d: [u8; 32] = h.finalize().into();
        let (sw, sh) = SCREENS[(d[1] as usize) % SCREENS.len()];
        DeviceProfile {
            screen_width: sw,
            screen_height: sh,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn derivation_is_deterministic_and_spreads_over_plausible_screens() {
        let a = DeviceProfile::derive("devbda37e6c");
        assert_eq!(a, DeviceProfile::derive("devbda37e6c"));
        assert!(SCREENS.contains(&(a.screen_width, a.screen_height)));
        let mut screens = std::collections::HashSet::new();
        for i in 0..20 {
            let d = DeviceProfile::derive(&format!("dev{i:08x}"));
            screens.insert((d.screen_width, d.screen_height));
        }
        assert!(screens.len() > 1, "derivation must spread over the pool");
    }
}
