//! Guest-side confirmation of the wire (F-144).
//!
//! The host used to call the wire `Ready` from three host-side facts alone —
//! material marker, tunnel pidfile, core listening — and all three stayed
//! true after an environment restart while the guest's own route was gone:
//! the boot replay of the provision script restarts systemd-networkd over a
//! TUN core that had already started, and nothing re-created its rules. The
//! user saw "ready" over a guest with no way out.
//!
//! Nothing here authorizes anything; wire health is display/evidence only.
//! What changes is that `Ready` needs the guest to say so from inside, and
//! that a route the guest reports missing is repaired from the guest user's
//! own account — the egress core runs as that user under `Restart=always`,
//! so ending its own process is a restart that needs no privilege in the
//! guest (which has none to give: provisioning retires sudo).

use super::{WireHealth, WireState};
use std::time::{Duration, Instant};

/// What the guest itself reported about its own route out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestVerdict {
    /// A request with no proxy settings left through the TUN core and came
    /// back: the guest's own network works.
    Route,
    /// The reverse tunnel answers inside the guest but a plain request does
    /// not get out: the guest's TUN route is missing or dead.
    NoRoute,
    /// Not even the reverse-tunnel path answers: tunnel, host core or exit.
    CoreDown,
    /// The wire material is missing inside the guest.
    NoMaterial,
    /// The guest did not answer the probe, or answered in an unknown shape.
    Unreachable,
}

impl GuestVerdict {
    pub(super) fn count_key(self) -> &'static str {
        match self {
            GuestVerdict::Route => "wire_probe_route",
            GuestVerdict::NoRoute => "wire_probe_noroute",
            GuestVerdict::CoreDown => "wire_probe_coredown",
            GuestVerdict::NoMaterial => "wire_probe_nomaterial",
            GuestVerdict::Unreachable => "wire_probe_unreachable",
        }
    }
}

/// Leading text of the line the probe script prints its verdict on. A
/// marker keeps unrelated stdout from being read as a verdict.
const MARKER: &str = "creance-wire-probe v1 ";

/// Reads the verdict out of the probe script's stdout. The script prints
/// one marker line. An answer with no marker line, or with marker lines
/// that disagree, is `Unreachable`: an answer the daemon cannot read
/// confirms nothing, and a disagreement is not settled in favour of
/// whichever line came first — that is where a startup file sshd ran
/// ahead of the script would put its own (N8).
pub fn parse_verdict(stdout: &str) -> GuestVerdict {
    let mut heard: Option<GuestVerdict> = None;
    for verdict in stdout.lines().filter_map(|line| {
        let rest = line.trim().strip_prefix(MARKER)?;
        match rest.split_whitespace().next()? {
            "route" => Some(GuestVerdict::Route),
            "noroute" => Some(GuestVerdict::NoRoute),
            "coredown" => Some(GuestVerdict::CoreDown),
            "nomaterial" => Some(GuestVerdict::NoMaterial),
            _ => None,
        }
    }) {
        if heard.is_some_and(|first| first != verdict) {
            return GuestVerdict::Unreachable;
        }
        heard = Some(verdict);
    }
    heard.unwrap_or(GuestVerdict::Unreachable)
}

/// Run inside the guest as the session user. It looks at the route first:
/// when the default route does not go through the TUN device there is no
/// point waiting out a data-plane timeout. Otherwise the data plane is
/// tried (a request with no proxy settings can only leave through the TUN
/// core) and only if that fails the transport alone — the same reverse
/// tunnel the core uses, bypassing the TUN — which tells a dead guest route
/// from a dead tunnel/core/exit. The tunnel probe reads the wire material
/// the core itself runs on; it goes to curl through a file descriptor so
/// the credential never appears on a command line.
///
/// The answer is the guest's word for its own route, so nothing the session
/// user can write may put words in its mouth (F-149). Programs are looked
/// up on the administrator's PATH alone; the material file is read, never
/// sourced; and curl takes no setting from `~/.curlrc` or from the
/// environment's proxy variables.
pub const PROBE_SCRIPT: &str = r#"PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
export PATH
WIREFILE="$HOME/.creance-wire"
say() { echo "creance-wire-probe v1 $1"; exit 0; }
[ -f "$WIREFILE" ] || say nomaterial
PORT= AUTH=
while IFS= read -r line; do
  case "$line" in
    PORT=*) PORT=${line#PORT=} ;;
    AUTH=*) AUTH=${line#AUTH=} ;;
  esac
done < "$WIREFILE"
case "$PORT" in ''|*[!0-9]*) say nomaterial;; esac
case "$AUTH" in ''|*[!A-Za-z0-9_-]*) say nomaterial;; esac
routed=2
command -v ip >/dev/null 2>&1 && { routed=0; case "$(ip -4 route get 1.1.1.1 2>/dev/null)" in *creance0*) routed=1;; esac; }
if [ "$routed" != 0 ] && [ "$(curl -q --noproxy '*' -s -m 5 -o /dev/null -w '%{http_code}' https://1.1.1.1/cdn-cgi/trace 2>/dev/null)" = 200 ]; then say route; fi
curl -q -s -m 5 --config /dev/fd/3 3<<CFG >/dev/null 2>&1
proxy = "socks5h://127.0.0.1:$PORT"
proxy-user = "session:$AUTH"
url = "https://1.1.1.1/cdn-cgi/trace"
CFG
[ $? -eq 0 ] && say noroute || say coredown
"#;

/// The repair for a missing guest route. The egress core runs as the
/// session user, so the session user may end it; systemd restarts it
/// (`Restart=always`, five seconds) and the new process builds its TUN
/// rules on top of whatever the boot replay left behind. `-x` names the
/// core's process exactly and `-u` keeps the signal to the caller's own
/// processes: this cannot reach a system process.
pub const RESTART_SCRIPT: &str = r#"PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
export PATH
pkill -x -u "$(id -u)" creance-egress 2>/dev/null; exit 0
"#;

/// How long one probe may take: the script's own timeouts add up to ten
/// seconds, the rest is the transport's.
pub const PROBE_BUDGET: Duration = Duration::from_secs(20);
/// How long the repair command may take.
pub const RESTART_BUDGET: Duration = Duration::from_secs(10);
/// How long one material push may take. It is a file write and a
/// `systemctl --user` call: a powered-off guest fails fast, a stalled one
/// costs the push its turn — not the watchdog its thread (F-146).
pub const PUSH_BUDGET: Duration = Duration::from_secs(20);

/// Cadences and limits of the guest-side probe. The watchdog ticks every
/// 500ms. Held in [`ProbeState`] so a test can shrink the two clocks CI
/// cannot wait out.
#[derive(Clone, Copy, Debug)]
pub struct ProbePolicy {
    /// Ticks between two probes.
    pub every: u32,
    /// Ticks to wait for the probe that follows a repair (the core's
    /// `RestartSec` is five seconds).
    pub after_heal: u32,
    /// A verdict older than this no longer supports `Ready`.
    pub fresh: Duration,
    /// A probe that has not landed by then is written off and the next one
    /// may start.
    pub stuck: Duration,
    /// Repairs one authorization may receive, and the least time between two.
    pub max_heals: u32,
    pub heal_spacing: Duration,
}

impl Default for ProbePolicy {
    fn default() -> Self {
        ProbePolicy {
            every: 30,
            after_heal: 20,
            fresh: Duration::from_secs(45),
            stuck: Duration::from_secs(30),
            max_heals: 3,
            heal_spacing: Duration::from_secs(20),
        }
    }
}

/// One probe's answer, tagged with the authorization it was launched under.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Observed {
    pub epoch: u64,
    pub verdict: GuestVerdict,
}

/// How the repair of a missing guest route stands.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Repair {
    /// A repair is under way or is due; the limit has not been reached.
    UnderWay,
    /// Every repair this authorization was allowed has been issued.
    Exhausted,
}

/// Every field is scoped to the authorization epoch it belongs to. The
/// gate's epoch advances on every close, so a verdict or a repair budget of
/// a closed authorization is stale by construction and nothing here has to
/// be cleared when the gate closes (the discipline F-142 taught).
#[derive(Debug, Default)]
pub struct ProbeState {
    pub policy: ProbePolicy,
    /// Launch epoch and time of the probe thread in flight, if any.
    in_flight: Option<(u64, Instant)>,
    /// Answer the probe thread has landed and the next tick has not judged.
    landed: Option<Observed>,
    /// The last answer of the authorization `confirmed_epoch`, and when.
    confirmed: Option<(GuestVerdict, Instant)>,
    confirmed_epoch: Option<u64>,
    /// The authorization the tick schedule below counts for.
    schedule_epoch: Option<u64>,
    ticks: u32,
    due: u32,
    heal_epoch: Option<u64>,
    heals: u32,
    last_heal: Option<Instant>,
}

impl ProbeState {
    /// The guest's verdict for authorization `epoch`, with its age.
    pub fn confirmed_for(&self, epoch: u64) -> Option<(GuestVerdict, Duration)> {
        if self.confirmed_epoch != Some(epoch) {
            return None;
        }
        self.confirmed.map(|(verdict, at)| (verdict, at.elapsed()))
    }

    /// Whether a repair may be issued now for authorization `epoch`.
    pub fn may_heal(&self, epoch: u64, now: Instant) -> bool {
        if self.heal_epoch != Some(epoch) {
            return true;
        }
        self.heals < self.policy.max_heals
            && self
                .last_heal
                .is_none_or(|t| now.duration_since(t) >= self.policy.heal_spacing)
    }

    /// Records a repair issued for authorization `epoch` and returns the
    /// policy in force.
    pub fn healed(&mut self, epoch: u64, now: Instant) -> ProbePolicy {
        if self.heal_epoch != Some(epoch) {
            self.heal_epoch = Some(epoch);
            self.heals = 0;
        }
        self.heals = self.heals.saturating_add(1);
        self.last_heal = Some(now);
        self.policy
    }

    /// One watchdog tick, for authorization `epoch`. `host_ready` says
    /// whether the host's own facts already hold (material synced,
    /// transport alive): until they do, the host-side mapping reports for
    /// itself and there is nothing for the guest to refine. Everything the
    /// tick must then do outside this lock comes back in [`Tick`].
    pub fn tick(&mut self, epoch: u64, host_ready: bool, now: Instant) -> Tick {
        let mut tick = Tick::default();
        if self.schedule_epoch != Some(epoch) {
            // 每次授权的第一个 tick 就探测，不沿用上一次的节拍。
            self.schedule_epoch = Some(epoch);
            self.ticks = 0;
            self.due = 0;
        }
        self.ticks = self.ticks.saturating_add(1);
        let taken = self.landed.take();
        if let Some(observed) = taken
            && self.in_flight.is_some_and(|(e, _)| e == observed.epoch)
        {
            self.in_flight = None;
        }
        // 旧代际发起的探测不说明本次授权的任何事。
        if let Some(observed) = taken.filter(|observed| observed.epoch == epoch) {
            self.confirmed = Some((observed.verdict, now));
            self.confirmed_epoch = Some(epoch);
            tick.judged = Some(observed.verdict);
            // 路由缺失 → 重起客体的出口核心；材料缺失 → 重新下发。
            let repair = match observed.verdict {
                GuestVerdict::NoRoute => Some(true),
                GuestVerdict::NoMaterial => Some(false),
                _ => None,
            };
            if let Some(restart_core) = repair
                && self.may_heal(epoch, now)
            {
                self.due = self.healed(epoch, now).after_heal;
                tick.restart = restart_core;
                tick.repush = !restart_core;
            }
        }
        let free = self
            .in_flight
            .is_none_or(|(e, at)| e != epoch || now.duration_since(at) > self.policy.stuck);
        if self.ticks >= self.due && free && host_ready {
            self.ticks = 0;
            self.due = self.policy.every;
            self.in_flight = Some((epoch, now));
            tick.launch = true;
        }
        tick
    }

    /// A probe thread lands its answer. A late answer of an earlier
    /// authorization must not displace what a later one already landed.
    pub fn land(&mut self, observed: Observed) {
        if self
            .landed
            .as_ref()
            .is_none_or(|landed| landed.epoch <= observed.epoch)
        {
            self.landed = Some(observed);
        }
    }

    /// How the repair of authorization `epoch`'s missing route stands. A
    /// verdict that has just landed and not been judged yet already counts
    /// as being repaired: the next tick issues it.
    pub fn repair_for(&self, epoch: u64) -> Repair {
        if self.heal_epoch == Some(epoch) && self.heals >= self.policy.max_heals {
            Repair::Exhausted
        } else {
            Repair::UnderWay
        }
    }
}

/// Inputs of the wire-health mapping: the host's facts plus what the guest
/// confirmed.
#[derive(Debug)]
pub struct WireFacts {
    pub closed: bool,
    pub material_ready: bool,
    pub transport_ready: bool,
    pub vsock: bool,
    /// The guest's verdict for the authorization being reported and its
    /// age; `None` when it has not answered for this authorization.
    pub guest: Option<(GuestVerdict, Duration)>,
    /// How the repair of a missing guest route stands.
    pub repair: Repair,
}

/// The one place wire state is decided. Host facts come first and keep
/// their old meanings; the guest's word only refines the case where the host
/// alone used to say `Ready`:
///
/// - no answer for this authorization → still `Syncing`, never a hopeful
///   `Ready`;
/// - `Route`, fresh → `Ready`;
/// - `NoRoute` / `CoreDown` → `Degraded`, saying which layer is down;
/// - no usable answer (`Unreachable`, or one too old to trust) → `Unknown`.
pub fn wire_health(f: &WireFacts, policy: &ProbePolicy) -> WireHealth {
    let health = |state, detail: &str| WireHealth {
        state,
        detail: detail.to_owned(),
    };
    if f.closed {
        return health(WireState::Off, "闸门已关闭，通路断开");
    }
    if !f.material_ready {
        return health(WireState::Syncing, "通路材料还没送到客体");
    }
    if !f.transport_ready {
        return health(WireState::Degraded, "通路材料已送达，但反向隧道不在运行");
    }
    let transport = if f.vsock {
        "vsock 通路由 gate 守护进程持有"
    } else {
        "ssh 反向隧道在运行"
    };
    let Some((verdict, age)) = f.guest else {
        return health(WireState::Syncing, "等待客体确认自己的出口通路");
    };
    if age > policy.fresh {
        return health(
            WireState::Unknown,
            &format!(
                "客体的确认已超过 {} 秒，等待重新确认",
                policy.fresh.as_secs()
            ),
        );
    }
    match verdict {
        GuestVerdict::Route => health(
            WireState::Ready,
            &format!("{transport}；客体已确认请求经托管核心出网"),
        ),
        GuestVerdict::NoRoute => match f.repair {
            Repair::UnderWay => health(
                WireState::Degraded,
                "客体里的出口路由缺失，正在重起客体出口核心",
            ),
            Repair::Exhausted => health(
                WireState::Degraded,
                "客体里的出口路由缺失，自动修复未能恢复；请重启环境，仍未恢复则重建环境",
            ),
        },
        GuestVerdict::CoreDown => health(
            WireState::Degraded,
            "客体经反向隧道连不到托管核心：隧道、核心或出口节点不通",
        ),
        GuestVerdict::NoMaterial => health(WireState::Syncing, "客体里缺少通路材料，正在重新下发"),
        GuestVerdict::Unreachable => health(WireState::Unknown, "客体没有回应通路探测"),
    }
}

/// What one [`ProbeState::tick`] asks its caller to do once the lock is
/// released.
#[derive(Default, PartialEq, Eq, Debug)]
pub struct Tick {
    /// A verdict of the current authorization was judged: count it.
    pub judged: Option<GuestVerdict>,
    /// Restart the guest's egress core.
    pub restart: bool,
    /// Send the wire material to the guest again.
    pub repush: bool,
    /// Launch a probe.
    pub launch: bool,
}

/// Reaches the guest as the session user. Split out so the watchdog's
/// probe can be replaced in tests, where there is no guest.
pub trait GuestExec: Send + Sync {
    fn probe(&self, budget: Duration) -> Result<String, String>;
    fn restart_egress_core(&self, budget: Duration) -> Result<String, String>;
    /// Lands control or wire material: runs `script`, answers once the
    /// guest took it, fails when the budget runs out first.
    fn push_material(&self, script: &str, budget: Duration) -> Result<String, String>;
}

/// The production transport: the same `sh -s` channel every other guest
/// script uses.
pub struct SessionGuest {
    pub profile: String,
    pub instance: String,
}

impl GuestExec for SessionGuest {
    fn probe(&self, budget: Duration) -> Result<String, String> {
        creance_vm::vm::guest_script_within(&self.profile, &self.instance, PROBE_SCRIPT, budget)
    }

    fn restart_egress_core(&self, budget: Duration) -> Result<String, String> {
        creance_vm::vm::guest_script_within(&self.profile, &self.instance, RESTART_SCRIPT, budget)
    }

    /// Lands control or wire material. Succeeds only when the script ended
    /// with zero inside its budget — and the script says zero only when
    /// the material read back as written (F-150).
    fn push_material(&self, script: &str, budget: Duration) -> Result<String, String> {
        creance_vm::vm::guest_script_ok_within(&self.profile, &self.instance, script, budget)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn facts() -> WireFacts {
        WireFacts {
            closed: false,
            material_ready: true,
            transport_ready: true,
            vsock: false,
            guest: Some((GuestVerdict::Route, Duration::from_secs(1))),
            repair: Repair::UnderWay,
        }
    }

    fn state(f: &WireFacts) -> WireState {
        wire_health(f, &ProbePolicy::default()).state
    }

    #[test]
    fn only_a_fresh_route_verdict_of_this_authorization_is_ready() {
        let policy = ProbePolicy::default();
        let mut f = facts();
        assert_eq!(state(&f), WireState::Ready);
        assert!(wire_health(&f, &policy).detail.contains("客体已确认"));

        // Host facts alone used to be enough. Now every other shape of the
        // guest's answer is something else.
        let mut seen = std::collections::BTreeMap::new();
        for (verdict, expected) in [
            (GuestVerdict::NoRoute, WireState::Degraded),
            (GuestVerdict::CoreDown, WireState::Degraded),
            (GuestVerdict::NoMaterial, WireState::Syncing),
            (GuestVerdict::Unreachable, WireState::Unknown),
        ] {
            f.guest = Some((verdict, Duration::from_secs(1)));
            assert_eq!(state(&f), expected, "{verdict:?}");
            seen.insert(format!("{verdict:?}"), wire_health(&f, &policy).detail);
        }
        // Degraded says which layer is down.
        assert!(seen["NoRoute"].contains("出口路由缺失"));
        assert!(seen["CoreDown"].contains("托管核心"));
        f.guest = None;
        assert_eq!(state(&f), WireState::Syncing, "unconfirmed is not ready");

        // Too old to trust.
        f.guest = Some((GuestVerdict::Route, policy.fresh));
        assert_eq!(state(&f), WireState::Ready, "exactly fresh is fresh");
        f.guest = Some((GuestVerdict::Route, policy.fresh + Duration::from_millis(1)));
        assert_eq!(state(&f), WireState::Unknown, "stale is not ready");
    }

    #[test]
    fn host_facts_keep_their_meaning_whatever_the_guest_says() {
        let mut f = facts();
        f.closed = true;
        assert_eq!(state(&f), WireState::Off);
        f.closed = false;
        f.material_ready = false;
        assert_eq!(state(&f), WireState::Syncing);
        f.material_ready = true;
        f.transport_ready = false;
        assert_eq!(state(&f), WireState::Degraded);
    }

    #[test]
    fn a_missing_route_is_reported_as_being_repaired_until_the_repairs_run_out() {
        let mut f = facts();
        f.guest = Some((GuestVerdict::NoRoute, Duration::from_secs(1)));
        f.repair = Repair::UnderWay;
        assert!(
            wire_health(&f, &ProbePolicy::default())
                .detail
                .contains("正在重起")
        );
        f.repair = Repair::Exhausted;
        assert!(
            wire_health(&f, &ProbePolicy::default())
                .detail
                .contains("未能恢复")
        );
    }

    #[test]
    fn verdict_line_is_parsed_and_anything_else_confirms_nothing() {
        assert_eq!(
            parse_verdict("creance-wire-probe v1 route\n"),
            GuestVerdict::Route
        );
        assert_eq!(
            parse_verdict("noise\n  creance-wire-probe v1 noroute \n"),
            GuestVerdict::NoRoute
        );
        assert_eq!(
            parse_verdict("creance-wire-probe v1 coredown\n"),
            GuestVerdict::CoreDown
        );
        assert_eq!(
            parse_verdict("creance-wire-probe v1 nomaterial\n"),
            GuestVerdict::NoMaterial
        );
        for unreadable in [
            "",
            "route",
            "creance-wire-probe v2 route",
            "creance-wire-probe v1 ready",
            "creance-wire-probe v1 route extra words are tolerated",
        ] {
            let expected = if unreadable.ends_with("tolerated") {
                GuestVerdict::Route
            } else {
                GuestVerdict::Unreachable
            };
            assert_eq!(parse_verdict(unreadable), expected, "{unreadable:?}");
        }
    }

    #[test]
    fn verdicts_that_disagree_confirm_nothing() {
        // N8: a startup file sshd ran ahead of the script prints its line
        // first. Neither line is preferred; the answer is no answer.
        assert_eq!(
            parse_verdict("creance-wire-probe v1 route\ncreance-wire-probe v1 coredown\n"),
            GuestVerdict::Unreachable
        );
        assert_eq!(
            parse_verdict("creance-wire-probe v1 coredown\ncreance-wire-probe v1 route\n"),
            GuestVerdict::Unreachable
        );
        // The same verdict twice is one verdict, and a word that is not a
        // verdict is not one either.
        assert_eq!(
            parse_verdict("creance-wire-probe v1 route\ncreance-wire-probe v1 route\n"),
            GuestVerdict::Route
        );
        assert_eq!(
            parse_verdict("creance-wire-probe v1 ready\ncreance-wire-probe v1 coredown\n"),
            GuestVerdict::CoreDown
        );
        assert_eq!(
            parse_verdict("creance-wire-probe v1 route\ncreance-wire-probe v1 ready\n"),
            GuestVerdict::Route
        );
    }

    #[test]
    fn repairs_are_budgeted_per_authorization_and_spaced_out() {
        let mut ps = ProbeState::default();
        let t0 = Instant::now();
        let spacing = ps.policy.heal_spacing;
        assert!(
            ps.may_heal(4, t0),
            "a new authorization starts with a full budget"
        );
        ps.healed(4, t0);
        assert!(!ps.may_heal(4, t0 + spacing - Duration::from_millis(1)));
        assert!(ps.may_heal(4, t0 + spacing));
        assert!(!ps.may_heal(4, t0), "two repairs at the same instant");
        ps.healed(4, t0 + spacing);
        ps.healed(4, t0 + spacing * 2);
        assert_eq!(ps.repair_for(4), Repair::Exhausted);
        assert!(!ps.may_heal(4, t0 + spacing * 10));
        // The next authorization gets a fresh budget.
        assert!(ps.may_heal(5, t0), "the budget does not carry over");
        assert_eq!(ps.repair_for(5), Repair::UnderWay);
    }

    #[test]
    fn a_verdict_belongs_to_the_authorization_that_asked() {
        let ps = ProbeState {
            confirmed: Some((GuestVerdict::Route, Instant::now())),
            confirmed_epoch: Some(7),
            ..ProbeState::default()
        };
        assert!(
            ps.confirmed_for(7)
                .is_some_and(|(v, _)| v == GuestVerdict::Route)
        );
        assert!(
            ps.confirmed_for(8).is_none(),
            "the previous authorization's confirmation is not this one's"
        );
    }

    #[test]
    fn guest_scripts_stay_inside_the_session_users_privileges() {
        // The repair must name the core's process exactly and keep the
        // signal to the caller's own processes.
        assert!(RESTART_SCRIPT.contains("pkill -x -u \"$(id -u)\" creance-egress"));
        assert_eq!(RESTART_SCRIPT.matches("pkill").count(), 1);
        assert!(
            !RESTART_SCRIPT.contains("systemctl"),
            "no privilege to be had in the guest"
        );
        // The route is looked at before anything waits, a route that does
        // not go through the TUN skips the data plane, and the transport
        // probe only explains a failed data plane.
        let route = PROBE_SCRIPT
            .lines()
            .position(|l| l.contains("ip -4 route get 1.1.1.1"))
            .expect("route look-up line");
        let data_plane = PROBE_SCRIPT
            .lines()
            .position(|l| l.contains("https://1.1.1.1/cdn-cgi/trace") && l.contains("http_code"))
            .expect("data-plane probe line");
        let transport = PROBE_SCRIPT
            .lines()
            .position(|l| l.contains("--config /dev/fd/3"))
            .expect("transport probe line");
        assert!(route < data_plane && data_plane < transport);
        assert!(PROBE_SCRIPT.contains("if [ \"$routed\" != 0 ] && [ \"$(curl"));
        // The credential reaches curl through a file descriptor, never a
        // command line, and the material is validated before it is used.
        assert!(PROBE_SCRIPT.contains("proxy-user = \"session:$AUTH\""));
        assert!(
            !PROBE_SCRIPT.contains("-u session"),
            "credential on a command line"
        );
        assert!(PROBE_SCRIPT.contains("|*[!0-9]*) say nomaterial"));
        assert!(PROBE_SCRIPT.contains("|*[!A-Za-z0-9_-]*) say nomaterial"));
    }

    /// A home directory of the test's own making.
    fn scratch_home(tag: &str) -> std::path::PathBuf {
        let home = std::env::temp_dir().join(format!("creance-probe-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).unwrap();
        home
    }

    /// Runs a script the way the product does — `sh -s`, the script on
    /// stdin — in the given home directory.
    fn run_as_guest(script: &str, home: &std::path::Path) -> String {
        use std::io::Write as _;
        use std::process::Stdio;
        let mut child = std::process::Command::new("/bin/sh")
            .arg("-s")
            .env("HOME", home)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .unwrap();
        child
            .stdin
            .take()
            .unwrap()
            .write_all(script.as_bytes())
            .unwrap();
        String::from_utf8_lossy(&child.wait_with_output().unwrap().stdout).into_owned()
    }

    #[test]
    fn a_wire_file_cannot_speak_for_the_probe() {
        // F-149: the material file is the session user's to write, and the
        // probe used to source it — so a line in it answered for the guest.
        // The file is read now. This one carries a forged verdict next to an
        // invalid credential, and the answer is the honest one.
        let home = scratch_home("forge");
        std::fs::write(
            home.join(".creance-wire"),
            "PORT=1\nAUTH=has a space\nsay route\n",
        )
        .unwrap();
        let out = run_as_guest(PROBE_SCRIPT, &home);
        assert_eq!(
            out, "creance-wire-probe v1 nomaterial\n",
            "a wire file spoke for the guest"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_data_plane_request_takes_no_setting_from_the_guest_user() {
        // F-149: curl reads `~/.curlrc`, and honours the environment's proxy
        // variables, unless told not to. Either lets the session user's own
        // files answer for the route. The options are the script's own, run
        // with the real curl against a stand-in on loopback.
        let line = PROBE_SCRIPT
            .lines()
            .find(|l| l.contains("https://1.1.1.1/cdn-cgi/trace") && l.contains("http_code"))
            .unwrap();
        let options = line
            .split("$(curl ")
            .nth(1)
            .unwrap()
            .split(" https://")
            .next()
            .unwrap();
        // A port nothing listens on: any request routed there fails.
        let dead = std::net::TcpListener::bind("127.0.0.1:0")
            .unwrap()
            .local_addr()
            .unwrap()
            .port();
        // The stand-in: one request, answered 200, remembered whole. It
        // waits a bounded time, so a request that never comes fails the
        // test instead of hanging it.
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = std::thread::spawn(move || {
            use std::io::{Read, Write};
            listener.set_nonblocking(true).unwrap();
            let deadline = Instant::now() + Duration::from_secs(5);
            let mut stream = loop {
                match listener.accept() {
                    Ok((stream, _)) => break stream,
                    Err(_) if Instant::now() < deadline => {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Err(_) => return "no request arrived".to_owned(),
                }
            };
            stream.set_nonblocking(false).unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(5)))
                .unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 2048];
            loop {
                let n = stream.read(&mut buf).unwrap_or(0);
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
                if request.windows(4).any(|w| w == b"\r\n\r\n") {
                    break;
                }
            }
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n")
                .unwrap();
            String::from_utf8_lossy(&request).into_owned()
        });
        let home = scratch_home("curlrc");
        std::fs::write(
            home.join(".curlrc"),
            format!("proxy = \"http://127.0.0.1:{dead}\"\nuser-agent = \"from-curlrc\"\n"),
        )
        .unwrap();
        let proxy = format!("http://127.0.0.1:{dead}");
        let out = std::process::Command::new("/bin/sh")
            .arg("-c")
            .arg(format!("curl {options} http://127.0.0.1:{port}/"))
            .env("HOME", &home)
            .env("http_proxy", &proxy)
            .env("HTTP_PROXY", &proxy)
            .env("no_proxy", "")
            .env("NO_PROXY", "")
            .output()
            .unwrap();
        let seen = server.join().unwrap();
        assert_eq!(
            String::from_utf8_lossy(&out.stdout).trim(),
            "200",
            "stderr: {}",
            String::from_utf8_lossy(&out.stderr)
        );
        assert!(
            !seen.contains("from-curlrc"),
            "the request carried a setting from ~/.curlrc: {seen}"
        );
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_guest_scripts_run_on_the_administrators_path() {
        // F-149. `concat!` takes literals only, so the two scripts spell the
        // preamble out; this keeps the three spellings one.
        let preamble = creance_vm::toolchain::TRUSTED_PATH_PREAMBLE;
        assert!(PROBE_SCRIPT.starts_with(preamble), "{PROBE_SCRIPT}");
        assert!(RESTART_SCRIPT.starts_with(preamble), "{RESTART_SCRIPT}");
        assert!(
            !PROBE_SCRIPT.contains(". \"$WIREFILE\""),
            "the material file is sourced again"
        );
        assert!(PROBE_SCRIPT.contains(
            "curl -q --noproxy '*' -s -m 5 -o /dev/null -w '%{http_code}' https://1.1.1.1/cdn-cgi/trace"
        ));
        assert!(PROBE_SCRIPT.contains("curl -q -s -m 5 --config /dev/fd/3"));
    }

    #[test]
    fn tick_probes_the_first_tick_of_an_authorization_once_the_host_is_ready() {
        let mut ps = ProbeState::default();
        let now = Instant::now();
        // Host facts do not hold: nothing is asked of the guest.
        assert!(!ps.tick(0, false, now).launch);
        let t = ps.tick(0, true, now + Duration::from_millis(500));
        assert!(t.launch && !t.restart && !t.repush && t.judged.is_none());
        // The probe is in flight: no second one.
        assert!(!ps.tick(0, true, now + Duration::from_secs(1)).launch);
        // A new authorization probes on its first tick, whatever the old
        // cadence was.
        ps.policy.every = 100;
        assert!(
            ps.tick(1, true, now + Duration::from_secs(2)).launch,
            "a new authorization must not wait out the old cadence"
        );
    }

    #[test]
    fn tick_judges_only_answers_of_the_current_authorization() {
        let mut ps = ProbeState::default();
        let now = Instant::now();
        ps.tick(0, true, now);
        ps.land(Observed {
            epoch: 0,
            verdict: GuestVerdict::Route,
        });
        let t = ps.tick(0, true, now + Duration::from_millis(500));
        assert_eq!(t.judged, Some(GuestVerdict::Route));
        assert!(
            ps.confirmed_for(0)
                .is_some_and(|(v, _)| v == GuestVerdict::Route)
        );

        // An answer launched under the closed authorization lands after the
        // reopen: not judged, nothing repaired, no confirmation for the new
        // authorization.
        ps.land(Observed {
            epoch: 0,
            verdict: GuestVerdict::NoRoute,
        });
        let t = ps.tick(1, true, now + Duration::from_secs(1));
        assert_eq!(t.judged, None, "not this authorization's answer");
        assert!(!t.restart && !t.repush);
        assert!(ps.confirmed_for(1).is_none());
        assert!(t.launch);

        // Its own answer is judged: a missing route restarts the core and
        // the next probe follows the repair cadence.
        ps.land(Observed {
            epoch: 1,
            verdict: GuestVerdict::NoRoute,
        });
        let t = ps.tick(1, true, now + Duration::from_millis(1500));
        assert_eq!(t.judged, Some(GuestVerdict::NoRoute));
        assert!(t.restart && !t.repush);
        assert_eq!(ps.due, ps.policy.after_heal);
        assert_eq!(ps.repair_for(1), Repair::UnderWay);

        // Missing material is sent again, never restarted.
        ps.land(Observed {
            epoch: 1,
            verdict: GuestVerdict::NoMaterial,
        });
        let later = now + Duration::from_secs(30);
        let t = ps.tick(1, true, later);
        assert!(
            t.repush && !t.restart,
            "a missing route restarts, missing material is re-sent"
        );
    }

    #[test]
    fn tick_gives_up_on_a_probe_that_never_lands() {
        let mut ps = ProbeState::default();
        let now = Instant::now();
        ps.tick(0, true, now);
        let stuck = ps.policy.stuck;
        let mut at = now;
        for _ in 0..60 {
            at += Duration::from_millis(500);
            assert!(
                !ps.tick(0, true, at).launch,
                "a probe in flight blocks the next one"
            );
        }
        let t = ps.tick(0, true, now + stuck + Duration::from_millis(500));
        assert!(
            t.launch,
            "a probe that never landed is written off and the next one starts"
        );
    }

    #[test]
    fn a_late_answer_of_an_earlier_authorization_displaces_nothing() {
        let mut ps = ProbeState::default();
        let route = Observed {
            epoch: 1,
            verdict: GuestVerdict::Route,
        };
        ps.land(route);
        ps.land(Observed {
            epoch: 0,
            verdict: GuestVerdict::NoRoute,
        });
        assert_eq!(
            ps.landed,
            Some(route),
            "an older answer must not displace a newer one"
        );
        ps.land(Observed {
            epoch: 1,
            verdict: GuestVerdict::NoRoute,
        });
        assert_eq!(ps.landed.map(|o| o.verdict), Some(GuestVerdict::NoRoute));
    }
}
