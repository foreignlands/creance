//! The cage gate: the host-side control service guarding every environment's
//! external networking.
//!
//! One gate per running instance, identified by a `cage-gate.json` record in
//! the instance directory (the private unix socket path, a bearer token, the run id
//! and an identifier for the selected configuration). The control protocol is HTTP over that socket:
//!
//! - `GET /status` → the current [`GateStatus`]
//! - `GET /binding` → status only for the matching, current record (host only)
//! - `POST /control` → one [`GateCommand`], authenticated with
//!   `Authorization: Bearer <token>` and `Host: gate`; anything else is 403
//!
//! Actions `check`/`fault`/`grant` open or probe the gate only while
//! the applied proxy configuration still validates; `close` tears it down
//! with a reason; `proxy-revision` adopts a changed exit after verifying the
//! rest of the configuration survived (or only the exit-policy binding was
//! completed), otherwise 409.
//!
//! The enforcement plane (per-connection allow/deny and guest DNS) is wired
//! to the VM's network layer; see ROADMAP. This module owns the control
//! plane, the state machine, and the records, all of which stand alone.

use creance_vm::config::{self, Config};
use serde::{Deserialize, Serialize};
use std::io::{Read, Write};
use std::os::unix::net::UnixListener;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The safety contract every status carries.
pub const POLICY: &str = "session-safety/3";

/// How long an opened gate may stay open without a renewal. Renewal is
/// earned by two passing exit samples in a row (see the watchdog's
/// `EvidenceState`): samples go out every 15s with a 10s budget each. So
/// this tolerates a sampler that is late or silent for four cadences — but
/// not two failed samples in a row. After two failures the second pass lands
/// at about the moment the lease runs out, and one failure alone leaves as
/// little as five seconds (F-161; it used to be put down here as "tolerates
/// two missed samples"). Two failures in a row close the gate; the fail-
/// closed direction was never in doubt. Raising this to 90s would make two
/// failures survivable — the owner's call, not made as of 2026-12-15.
const OPEN_LEASE: Duration = Duration::from_secs(60);
/// Why the gate closes itself when the guest's way out stayed broken through
/// every repair one authorization gets (F-159).
const WIRE_GIVE_UP: &str = "客体的网络通路不通，自动修复没有成功；请重新联网，仍未恢复时重启环境";
/// The give-up after every restart of the guest's egress core (F-177): the
/// way out itself was fine each time — the route was missing with the tunnel
/// answering — so 「请重新联网」 would send the owner where nothing is wrong.
const WIRE_GIVE_UP_CORE: &str =
    "客体的出口核心重起了几次仍然不通；网络本身正常时，环境里可能有进程在停住它：请重启环境并检查";
/// One authorization may never live longer than this, however many samples
/// pass: the owner must re-run the full gate-open flow. Held per gate as
/// `GateInner::open_max` so a test can shorten the one clock CI cannot wait out.
const OPEN_MAX: Duration = Duration::from_secs(30 * 60);
/// Exit-evidence sampling cadence; the watchdog ticks every 500ms.
const EVIDENCE_EVERY_TICKS: u32 = 30;
/// How long a check window may run before the gate closes itself.
const CHECK_LEASE: Duration = Duration::from_secs(180);

/// The gate's control material as it is written into the guest: the
/// bridge's port and the bearer, as one `printf` — the write, and what the
/// read-back is compared with.
pub fn control_material(tcp_port: u16, token: &str) -> String {
    format!("printf '%s\\n%s\\n' '{tcp_port}' '{token}'")
}

/// The script that lands material in the guest, in the shape every push
/// uses — the watchdog's and `up`'s first one alike (F-150): written under
/// `umask 077`, read back, and only then does the script end well.
pub fn landing_script(before: &str, file: &str, write: &str, after: &str) -> String {
    Gate::landing(before, file, write, after)
}
mod client;
mod core;
mod daemon;
pub mod plugin;
mod probe;
#[cfg(test)]
mod tests;
#[cfg(target_os = "linux")]
mod vsock;
// macOS/Lima has no vhost-vsock device — the stub keeps the gate struct
// platform-uniform: `start` always fails there, so the watchdog takes the
// ssh -R fallback on every leg and the type system never special-cases.
#[cfg(not(target_os = "linux"))]
mod vsock {
    pub struct VsockBridge;
    impl VsockBridge {
        pub fn start(_port: u16) -> Result<VsockBridge, String> {
            Err("vhost-vsock does not exist on this platform".to_owned())
        }
    }
}
pub use client::*;
pub use daemon::*;
use probe::{GuestExec, ProbeState};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GateRecord {
    pub socket: String,
    pub token: String,
    pub run_id: String,
    /// Digest of the canonical profile directory plus the selected filename.
    /// Missing on old records: usable for shutdown only, never for reuse.
    #[serde(default)]
    pub config_id: String,
    /// Loopback TCP port the control plane also serves — the guest's
    /// authenticated plugin bridge rides an `ssh -R` forward to it
    /// (0 = bridge disabled).
    #[serde(default)]
    pub tcp_port: u16,
    /// Managed proxy port this daemon's wire forwards to. Zero means a
    /// legacy record from before endpoint relocation existed; those records
    /// come from the fixed-default-port era and are interpreted accordingly.
    #[serde(default)]
    pub proxy_port: u16,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum GateState {
    Closed,
    Checking,
    Open,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WireState {
    Off,
    /// Material is still on its way to the guest, or the guest has not yet
    /// confirmed its own route for the authorization being reported.
    Syncing,
    /// The guest itself confirmed, from inside, that a request leaves
    /// through the managed core. Host-side facts alone never get here.
    Ready,
    /// The material is there but the path is down somewhere: transport,
    /// the guest's own route, or beyond the tunnel.
    Degraded,
    /// The guest gave no usable answer.
    #[default]
    Unknown,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct WireHealth {
    pub state: WireState,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct GateStatus {
    pub state: GateState,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub reason: String,
    pub run_id: String,
    pub policy: String,
    pub epoch: u64,
    /// Identifies the open check window; a grant must carry it back.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub check_id: String,
    /// Unix epoch seconds when the current check/open window started;
    /// 0 when the gate is closed. This is display/diagnostic metadata, not
    /// an authorization input.
    #[serde(default)]
    pub opened_at: u64,
    /// Seconds left before the current window closes; 0 when closed or expired.
    /// Passing evidence renews the lease clock, but the one-shot hard cap can
    /// make this smaller than the renewable lease remainder.
    #[serde(default)]
    pub lease_remaining_s: u64,
    /// Seconds since the current one-shot authorization; the hard-cap clock.
    #[serde(default)]
    pub open_for_s: u64,
    /// Hard cap for one authorization, in seconds.
    #[serde(default)]
    pub max_open_s: u64,
    #[serde(default, skip_serializing_if = "std::collections::BTreeMap::is_empty")]
    pub counts: std::collections::BTreeMap<String, u64>,
    /// Health of the guest wire: host-side material sync and transport
    /// ownership, plus — for `Ready` — the guest's own confirmation that
    /// its traffic leaves through the managed core. Display/evidence only;
    /// never authorization.
    #[serde(default)]
    pub wire: WireHealth,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GateCommand {
    pub action: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub report_id: String,
    #[serde(default)]
    pub report: Option<SafetyReport>,
    #[serde(default)]
    pub plugin: String,
    #[serde(default)]
    pub args: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct SafetyReport {
    pub report_id: String,
    /// Binding dimensions (F-036, first slice of the Go contract): the
    /// gate's run the report was produced for, and when. A report minted
    /// for another gate (or another lifetime of this one) must not open
    /// this gate; stale reports die with the check window. The Go
    /// contract's configuration-fingerprint binding lands with the 0.6
    /// authorization-set alignment.
    #[serde(default)]
    pub run_id: String,
    /// Unix epoch seconds; 0 = absent (refused by the grant check).
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub checks: std::collections::BTreeMap<String, String>,
}

impl SafetyReport {
    /// The checks the gate requires before opening: every critical one must
    /// have passed, mirroring the Go gate's authorization set.
    const REQUIRED: &'static [&'static str] = &[
        "egress_policy",
        "fail_closed",
        "udp_policy",
        "ipv6_policy",
        "exit_consistency",
    ];

    fn authorizes(&self) -> bool {
        Self::REQUIRED
            .iter()
            .all(|c| self.checks.get(*c).map(String::as_str) == Some("passed"))
    }
}

struct GateInner {
    state: GateState,
    reason: String,
    epoch: u64,
    /// Wall-clock anchor of the current check/open window. Evidence renewal
    /// must not move it; it answers "how long has this window existed".
    opened_at: Option<Instant>,
    /// Start of the current renewable lease. Unlike opened_at, passing
    /// evidence resets this clock.
    lease_started_at: Option<Instant>,
    lease: Duration,
    /// Start of the current one-shot authorization; independent of the
    /// renewable lease, so a stream of passing samples cannot keep one
    /// authorization alive forever.
    authorized_at: Option<Instant>,
    /// How long that one-shot authorization may last; `OPEN_MAX` unless a
    /// test shortens it.
    open_max: Duration,
    report: Option<SafetyReport>,
    check_id: String,
    counts: std::collections::BTreeMap<String, u64>,
    /// The configuration snapshot this gate started with; `proxy-revision`
    /// compares the freshly loaded config against it.
    recorded: Config,
}

impl GateInner {
    fn status(&self, run_id: &str) -> GateStatus {
        let (opened_at, lease_remaining_s) = if let Some(opened) = self.opened_at {
            let elapsed = opened.elapsed();
            let lease_elapsed = self.lease_started_at.unwrap_or(opened).elapsed();
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let lease_remaining = self
                .lease
                .checked_sub(lease_elapsed)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            // The hard one-shot authorization cap wins over renewable lease
            // time; otherwise status can promise seconds the watchdog will
            // never actually grant.
            let hard_cap_remaining = if self.state == GateState::Open
                && let Some(authorized) = self.authorized_at
            {
                self.open_max
                    .checked_sub(authorized.elapsed())
                    .map(|d| d.as_secs())
                    .unwrap_or(0)
            } else {
                u64::MAX
            };
            let remaining = lease_remaining.min(hard_cap_remaining);
            (now.saturating_sub(elapsed.as_secs()), remaining)
        } else {
            (0, 0)
        };
        GateStatus {
            state: self.state.clone(),
            reason: self.reason.clone(),
            run_id: run_id.to_owned(),
            policy: POLICY.to_owned(),
            epoch: self.epoch,
            check_id: self.check_id.clone(),
            opened_at,
            lease_remaining_s,
            open_for_s: self
                .authorized_at
                .map(|t| t.elapsed().as_secs())
                .unwrap_or(0),
            max_open_s: self.open_max.as_secs(),
            counts: self.counts.clone(),
            wire: WireHealth::default(),
        }
    }

    /// Whether the gate is open under authorization `epoch` — whether a
    /// snapshot taken while it was open still describes what is open now.
    /// A close advances the epoch, so a closed authorization never answers
    /// for the one after it (F-168).
    fn open_under(&self, epoch: u64) -> bool {
        self.state == GateState::Open && self.epoch == epoch
    }

    /// Closes the gate. Closing a closed gate is nothing (F-168): callers
    /// on several threads each believe they are first — the watchdog on
    /// its lease, its fuse and its repairs, a serve thread on the owner's
    /// word — and a second close used to advance the epoch again, count
    /// again, and overwrite the reason with one that did not close it.
    fn close(&mut self, reason: &str) {
        if self.state == GateState::Closed {
            return;
        }
        self.state = GateState::Closed;
        self.reason = truncate_utf8(reason, 200).to_owned();
        self.epoch += 1;
        self.opened_at = None;
        self.lease_started_at = None;
        self.authorized_at = None;
        self.report = None;
        self.check_id.clear();
        *self.counts.entry("closed".to_owned()).or_default() += 1;
    }
}

/// Length-safe constant-time equality for secret comparisons (FINDING-008;
/// F-135: the workbench's token gate uses it too). A length mismatch is
/// answered at once — a token's length says nothing about it — and every
/// byte pair is read, whatever an early mismatch would already have proven.
pub fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (x, y) in a.iter().zip(b) {
        diff |= x ^ y;
    }
    diff == 0
}

/// The longest prefix of `s` that is at most `max` BYTES and ends on a
/// char boundary. FINDING-008: the previous implementation measured in
/// chars, so multi-byte text barely truncated at all.
fn truncate_utf8(s: &str, max: usize) -> &str {
    if s.len() <= max {
        return s;
    }
    let mut end = 0;
    for (i, ch) in s.char_indices() {
        if i + ch.len_utf8() > max {
            break;
        }
        end = i + ch.len_utf8();
    }
    &s[..end]
}

pub struct Gate {
    profile_dir: String,
    instance: String,
    proxy_port: u16,
    run_id: String,
    /// The control-plane bearer, read into memory at start (F-037: the
    /// per-request re-read of the record file degraded to an empty token
    /// whenever the file was unreadable — chmod 000, or the removal window
    /// during close — and `constant_time_eq("", "")` let a credential-less
    /// process drive check→grant→open). Holding our own token also means a
    /// renamed-over loser never accepts the winner's.
    token: String,
    inner: Mutex<GateInner>,
    shutdown: AtomicBool,
    config_path: String,
    record_path: String,
    socket_path: String,
    listener: Mutex<Option<UnixListener>>,
    /// The guest-facing TCP bridge (plugin calls); bound on loopback,
    /// forwarded into the guest by `ssh -R`.
    tcp_listener: Mutex<Option<std::net::TcpListener>>,
    /// Its bound port — the watchdog forwards this into the guest while
    /// the gate is up and reaps the forward when it closes.
    tcp_port: u16,
    /// Periodic exit-evidence sampling (0.6.6): the watchdog launches a
    /// trace fetch through the managed core every ~30s while Open and
    /// drops the result here; a country that diverges from the
    /// grant-time observation convicts (node flip / subscription
    /// reroute), a failed sample only counts — upstream may flap.
    evidence: Mutex<EvidenceState>,
    /// The guest-side wire probe (F-144): what the guest confirmed about
    /// its own route, tagged by authorization epoch, and its repair budget.
    probe: Mutex<ProbeState>,
    /// How the probe reaches the guest. `SessionGuest` in production;
    /// tests install a scripted stand-in, since they have no guest.
    guest: Mutex<Arc<dyn GuestExec>>,
    /// Whether a material push of each kind (control, wire) is in flight.
    /// The pushes run off the watchdog thread (F-146), so this — not the
    /// thread itself — keeps two pushes of one kind from overlapping.
    push_inflight: [AtomicBool; 2],
    /// vsock guest CID from the instance record: >0 switches the
    /// dataplane from `ssh -R` to the AF_VSOCK bridge below. 0 = legacy
    /// instance (or macOS/Lima, which has no vsock device).
    hw_cid: u32,
    /// The own-wire bridge, live only while the gate is non-Closed.
    vbridge: Mutex<Option<vsock::VsockBridge>>,
    /// The control-plane bridge (plugin channel) on the daemon's
    /// tcp_port — unlike the data wire it lives while the DAEMON lives,
    /// independent of gate state. Absent = the gatebridge ssh -R serves.
    cbridge: Mutex<Option<vsock::VsockBridge>>,
}

/// A landed exit sample together with the authorization epoch the sampler
/// was LAUNCHED under. The tag travels with the result: nothing that happens
/// after launch (a close, a re-open) can re-label it.
struct SampledExit {
    epoch: u64,
    outcome: Result<(Config, creance_net::trace::ExitSample, bool), String>,
}

/// Every field is scoped to the authorization epoch it belongs to. The gate's
/// epoch advances on every close, so evidence of a closed authorization is
/// stale by construction and nothing here has to be cleared when the gate
/// closes. The slot used to carry one shared `epoch` that the close path
/// re-stamped to the NEW epoch, which let a sampler launched before the
/// close land afterwards as evidence of the next authorization (F-142).
#[derive(Default)]
struct EvidenceState {
    /// Epoch of the sampler thread in flight, if any. A sampler left over
    /// from a closed authorization does not block a fresh one.
    in_flight: Option<u64>,
    /// Landed sample the watchdog tick has not judged yet.
    result: Option<SampledExit>,
    /// Consecutive passing samples of authorization `streak_epoch`. Renewal
    /// needs two, so one lucky relay hop cannot buy a lease.
    streak: u32,
    /// The authorization `streak` counts for; a sample of another epoch
    /// neither adds to it nor resets it.
    streak_epoch: u64,
    /// 500ms ticks since the last sample start.
    ticks: u32,
}

/// Conviction rule for a sampled exit against the grant-time baseline.
/// Country drift is the first gate, but country alone is not the policy: the
/// sample re-runs the exact grant-time exit policy (static anchor, mainland
/// deny list, scope) and the four-tuple fingerprint, so a relay that swaps
/// the anchor inside the same country still closes the wire. IP-only drift
/// is counted, never convicted (relay pools rotate same-country exits).
fn evidence_verdict(
    cfg: &Config,
    report: Option<&SafetyReport>,
    sample: &creance_net::trace::ExitSample,
) -> Option<String> {
    let baseline = report.and_then(|r| r.checks.get("exit_country"))?;
    if baseline.is_empty() {
        return None;
    }
    if sample.country != *baseline {
        return Some(format!("出口证据漂移：{baseline} → {}", sample.country));
    }
    let location = creance_vm::exit_policy::Location {
        ip: sample.ip.clone(),
        country_code: sample.country.clone(),
        region: String::new(),
        city: String::new(),
        country: String::new(),
        region_code: String::new(),
        timezone: String::new(),
    };
    let (state, message) = cfg.exit_policy.evaluate(&sample.ip, Some(&location));
    if state != creance_vm::exit_policy::State::Passed {
        return Some(format!("出口政策漂移：{message}"));
    }
    if let Some(Err(reason)) = creance_vm::exit_policy::fingerprint_verdict(
        &sample.country,
        &cfg.timezone,
        &cfg.locale,
        &cfg.browser_language,
    ) {
        return Some(format!("出口指纹漂移：{reason}"));
    }
    None
}

/// The owner of one running gate: keeps the server alive while held, stops
/// it and removes its record and socket directory on drop.
pub struct GateHandle {
    gate: Arc<Gate>,
    pub record: GateRecord,
    instance_dir: String,
    /// Cleared by `disown`: a handle renamed over by a successor must not
    /// delete the successor's record on drop (F-028's last twist — the
    /// loser's parting shot used to erase the winner, cascading into a
    /// full gate collapse).
    owns_record: AtomicBool,
}

impl GateHandle {
    /// Declares the published record no longer ours (a successor renamed
    /// over it): drop will still stop this gate's server and socket, but
    /// leaves the winner's record — and with it the wire — untouched.
    pub fn disown(&self) {
        self.owns_record.store(false, Ordering::Relaxed);
    }
}

impl Drop for GateHandle {
    fn drop(&mut self) {
        self.gate.shutdown();
        if self.owns_record.load(Ordering::Relaxed)
            && let Ok(_lock) = daemon::record_lock(&self.instance_dir)
            && let Ok(client) = GateClient::open(&self.instance_dir)
            && client.record == self.record
        {
            let _ = client.remove_current(&self.instance_dir);
        }
    }
}

/// RFC 9112 status lines carry a reason phrase; strict parsers reject a
fn reason(status: u16) -> &'static str {
    match status {
        200 => "OK",
        400 => "Bad Request",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        500 => "Internal Server Error",
        _ => "Status",
    }
}

/// Locks a gate mutex, recovering from a poisoned lock (a panicked handler
/// must not cascade into every later call).
fn lock_or_recover<T>(mutex: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    mutex.lock().unwrap_or_else(|e| e.into_inner())
}
fn error_json(message: &str) -> Vec<u8> {
    serde_json::json!({ "error": message })
        .to_string()
        .into_bytes()
}
