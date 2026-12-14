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
//!
//! Two things the eighth night audit found (F-159, F-160), 2026-12-15:
//! a repair used to follow one probe's word, and a tunnel that did not
//! answer got no repair at all — the gate then stayed open over a guest
//! with no way out until the hard cap. Now a route or tunnel fault needs
//! two probes in a row to say the same thing before anything is touched
//! (each probe step allows five seconds, and a download in flight can
//! squeeze a healthy path past them); the tunnel is repaired by raising
//! it again on the host; and when every repair one authorization gets
//! has been tried and the guest still says broken, the watchdog is told
//! to close the gate rather than leave it open.
//!
//! Three more the ninth found the same day. A core that had been stopped
//! (SIGSTOP) holds a pending SIGTERM until something continues it, so
//! the repair for a missing route did nothing to the very shape it was
//! meant for, and spent its budget on it (F-167): the restart now ends
//! with a SIGKILL, for whatever is still standing two seconds after the
//! polite signal. A download in flight could push both probe steps past
//! five seconds for as long as it ran, which reads as `CoreDown`; two
//! probes in a row then raised the tunnel again — cutting that very
//! download — and three such repairs closed the gate (F-170). The probe
//! that follows a route or tunnel fault now waits longer at each step,
//! and a path that answers only then is reported [`GuestVerdict::Slow`],
//! which is no fault and repairs nothing. And sending missing material
//! again drew on the same budget as those repairs, so a session user who
//! deleted it four times closed the owner's gate (F-166): material is
//! sent again as often as it is missing, at a spaced rate, and never
//! gives up.

use super::{WireHealth, WireState};
use std::time::{Duration, Instant};

/// What the guest itself reported about its own route out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GuestVerdict {
    /// A request with no proxy settings left through the TUN core and came
    /// back: the guest's own network works.
    Route,
    /// The guest got out, but not within the ordinary probe's patience:
    /// the path is squeezed, not broken. Only the confirming probe says
    /// it (see [`probe_script`]). It is no fault — nothing is repaired on
    /// its word — and it ends any streak of faults before it.
    Slow,
    /// The reverse tunnel answers inside the guest but a plain request does
    /// not get out: the guest's TUN route is missing or dead.
    NoRoute,
    /// Not even the reverse-tunnel path answers: tunnel, host core or exit.
    CoreDown,
    /// The tunnel's own port inside the guest will not take the request —
    /// nothing listens there, or what listens cuts the connection at once.
    /// Whatever the host's ssh process says, the guest's end of the tunnel
    /// is not serving.
    NoTunnel,
    /// The wire material is missing inside the guest.
    NoMaterial,
    /// The guest did not answer the probe, or answered in an unknown shape.
    Unreachable,
}

impl GuestVerdict {
    pub(super) fn count_key(self) -> &'static str {
        match self {
            GuestVerdict::Route => "wire_probe_route",
            GuestVerdict::Slow => "wire_probe_slow",
            GuestVerdict::NoRoute => "wire_probe_noroute",
            GuestVerdict::CoreDown => "wire_probe_coredown",
            GuestVerdict::NoTunnel => "wire_probe_notunnel",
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
            "slow" => Some(GuestVerdict::Slow),
            "noroute" => Some(GuestVerdict::NoRoute),
            "coredown" => Some(GuestVerdict::CoreDown),
            "notunnel" => Some(GuestVerdict::NoTunnel),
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
/// The tunnel step goes by curl's own status, which tells three things
/// apart (measured with curl 8.5 and 8.7, 2026-12-15). A request that goes
/// through is a missing route (`noroute`). Status 7 — it could not connect
/// to the port, or the connection was cut before anything was said — is
/// the tunnel not serving at the guest's end (`notunnel`). Status 28 (a
/// step that waited out its time) and 97 (the proxy took the connection
/// and did not serve) are the path beyond the guest being down — or only
/// squeezed, which one five-second step cannot tell apart.
///
/// That last part is what the confirming form settles (F-170). The
/// watchdog sends this script with `CREANCE_PROBE_CONFIRM=1` set right
/// behind the PATH preamble when the probe before it said the route or the
/// tunnel was broken ([`probe_script`]). A step that came to nothing in
/// its five seconds is then tried once more with twenty: a path that
/// answers only then is reported `slow` — squeezed, not broken — which is
/// no fault, ends the streak and repairs nothing. A path that answers
/// within the five says what it always said, so a fault that is over by
/// the time the long probe asks reads as fine at once. A long download
/// used to read as `coredown` twice in a row, and every such pair raised
/// the tunnel again, cutting the download it was blamed on. A port that
/// refuses at once is not squeezed and is not tried again.
///
/// The answer is the guest's word for its own route, so nothing the session
/// user can write may put words in its mouth (F-149). Programs are looked
/// up on the administrator's PATH alone; the material file is read, never
/// sourced; and curl takes no setting from `~/.curlrc` or from the
/// environment's proxy variables.
pub const PROBE_SCRIPT: &str = r#"PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
export PATH
# 每一步先等 SHORT 秒。复核的那一次（CREANCE_PROBE_CONFIRM=1，由宿主加在上面 PATH 的两行后面）
# 没等到的再等 LONG 秒：短等不成、长等得成的，是「挤」，不是「坏」（slow）。
SHORT=5 LONG=20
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
# 数据面：不带任何代理设置的请求只能经 TUN 核心出去。参数是这一步最多等几秒，答的是
# HTTP 状态码。
data_plane() {
  curl -q --noproxy '*' -s -m "$1" -o /dev/null -w '%{http_code}' https://1.1.1.1/cdn-cgi/trace 2>/dev/null
}
if [ "$routed" != 0 ]; then
  code=$(data_plane "$SHORT")
  if [ "$code" = 200 ]; then say route; fi
  # 复核：短等没等到，再等 LONG 秒。等到了就是挤（slow），不是坏。
  if [ "$CREANCE_PROBE_CONFIRM" = 1 ]; then
    code=$(data_plane "$LONG")
    [ "$code" = 200 ] && say slow
  fi
fi
# 经隧道的一步，绕开客体的出口核心。参数是这一步最多等几秒；凭据经文件描述符交给
# curl，不出现在命令行上。
tunnel_step() {
  curl -q -s -m "$1" --config /dev/fd/3 3<<CFG >/dev/null 2>&1
proxy = "socks5h://127.0.0.1:$PORT"
proxy-user = "session:$AUTH"
url = "https://1.1.1.1/cdn-cgi/trace"
CFG
}
tunnel_step "$SHORT"
rc=$?
# 0：经隧道走得通，是客体自己的路由坏了。7：这个端口没人接，或者一接上就被切断——客体的这一头
# 没有人在服务；这不是挤，不用复核。其余（等到超时的 28、接了连接却不成事的 97……）：隧道、
# 核心或出口不通，或者只是被挤——复核的那一次才分得开。
case $rc in
  0) say noroute ;;
  7) say notunnel ;;
esac
if [ "$CREANCE_PROBE_CONFIRM" = 1 ]; then
  tunnel_step "$LONG"
  rc=$?
  # 这次走通了：是挤（slow），不是坏。
  [ "$rc" = 0 ] && say slow
fi
case $rc in
  0) say noroute ;;
  7) say notunnel ;;
  *) say coredown ;;
esac
"#;

/// The probe as it is sent: the script itself, or — after a probe said
/// the route or the tunnel is broken — the same script with one line
/// added behind the PATH preamble that makes it wait longer at each step
/// and report a path that answers only then as squeezed (F-170). The line
/// is the host's own, and nothing stands before the preamble.
pub fn probe_script(confirming: bool) -> String {
    if !confirming {
        return PROBE_SCRIPT.to_owned();
    }
    let preamble = creance_vm::toolchain::TRUSTED_PATH_PREAMBLE;
    debug_assert!(PROBE_SCRIPT.starts_with(preamble));
    format!(
        "{preamble}CREANCE_PROBE_CONFIRM=1\n{}",
        &PROBE_SCRIPT[preamble.len()..]
    )
}

/// The repair for a missing guest route. The egress core runs as the
/// session user, so the session user may end it; systemd restarts it
/// (`Restart=always`, five seconds) and the new process builds its TUN
/// rules on top of whatever the boot replay left behind. `-x` names the
/// core's process exactly and `-u` keeps the signal to the caller's own
/// processes: this cannot reach a system process.
///
/// Polite first, then sure (F-167). On the guest's Linux a SIGTERM stays
/// pending in a process that was stopped (`SIGSTOP`) until something
/// continues it — and a core that will not move is the shape this repair
/// is for. On the real machine (2026-12-15) three polite restarts left a
/// stopped core standing with its pid unchanged, and the gate gave up. So
/// two seconds after the polite signal whatever is still there gets the
/// one signal no state keeps out.
pub const RESTART_SCRIPT: &str = r#"PATH=/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin
export PATH
pkill -x -u "$(id -u)" creance-egress 2>/dev/null
# 给核心两秒钟自己退；停住的、卡死的收不到也退不了，两秒钟后当场结束。
sleep 2
pkill -KILL -x -u "$(id -u)" creance-egress 2>/dev/null
exit 0
"#;

/// How long one probe may take: the script's own timeouts add up to ten
/// seconds, the rest is the transport's.
pub const PROBE_BUDGET: Duration = Duration::from_secs(20);
/// How long the confirming probe may take: its steps add up to fifty
/// seconds at the worst (each of the two tried short and then long), the
/// rest is the transport's.
pub const CONFIRM_BUDGET: Duration = Duration::from_secs(60);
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
    /// Ticks to wait, counted from the repair, for the probe that follows
    /// one that raises the tunnel again or sends the material again.
    pub after_heal: u32,
    /// The same for the probe that follows a restart of the guest's core.
    /// Longer, because the core takes time to be replaced: on the real
    /// machine (2026-12-15) the new one first answered eleven to nineteen
    /// seconds after it was killed. A probe that starts before then asks
    /// a core that is not there yet, and a request born inside that window
    /// was seen to wait out its whole time without ever being answered —
    /// so the probe said `noroute` over a core that had just come up, and
    /// the next restart killed that one.
    pub after_restart: u32,
    /// Probes in a row that must say a route or tunnel fault is there
    /// before it is repaired. Missing material is a look at a file and
    /// needs one.
    pub confirm: u32,
    /// How long each step of the confirming probe allows a path to answer
    /// in on its second try — the script's own long step. Decides when
    /// such a probe is written off, which must be after it can legitimately
    /// still be waiting.
    pub confirm_wait: Duration,
    /// A verdict older than this no longer supports `Ready`.
    pub fresh: Duration,
    /// A probe that has not landed by then is written off and the next one
    /// may start (a confirming probe gets longer still).
    pub stuck: Duration,
    /// Route and tunnel repairs one authorization may receive. Missing
    /// material is not budgeted: it is sent again as often as it is
    /// missing (F-166).
    pub max_heals: u32,
    /// The least time between two repairs, and between two re-sends of
    /// the material.
    pub heal_spacing: Duration,
    /// How many times a fault may come back as only `slow` in one
    /// authorization before the wire says that is what is happening
    /// (F-173). The count is never taken back (F-179).
    pub slow_rounds: u32,
}

impl Default for ProbePolicy {
    fn default() -> Self {
        ProbePolicy {
            every: 30,
            after_heal: 20,
            after_restart: 50,
            confirm: 2,
            confirm_wait: Duration::from_secs(20),
            fresh: Duration::from_secs(45),
            stuck: Duration::from_secs(30),
            max_heals: 3,
            heal_spacing: Duration::from_secs(20),
            slow_rounds: 3,
        }
    }
}

/// What a verdict says is broken, and so what is done about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Fault {
    /// The guest's own route: its egress core is restarted.
    Route,
    /// The tunnel or what is beyond it: the tunnel is raised again on the
    /// host. The tunnel step of the probe bypasses the guest's egress
    /// core by design — that is what tells a dead route from a dead
    /// tunnel — so restarting that core is not the repair here.
    Path,
    /// The wire material: it is sent again.
    Material,
}

fn fault_of(verdict: GuestVerdict) -> Option<(Fault, bool)> {
    // 材料在不在，看一眼就知道，不用第二次佐证；前两种要。
    match verdict {
        GuestVerdict::NoRoute => Some((Fault::Route, true)),
        GuestVerdict::CoreDown | GuestVerdict::NoTunnel => Some((Fault::Path, true)),
        GuestVerdict::NoMaterial => Some((Fault::Material, false)),
        // 「挤」不是坏：不修，也算不上连着说坏。
        GuestVerdict::Route | GuestVerdict::Slow | GuestVerdict::Unreachable => None,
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
    /// One probe said something is broken; the next one confirms it
    /// before anything is touched.
    Confirming,
    /// A repair is under way or is due; the limit has not been reached.
    UnderWay,
    /// Every repair this authorization was allowed has been issued.
    Exhausted,
}

/// The probe thread in flight.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Flight {
    epoch: u64,
    /// When the probe is written off. The policy's `stuck`, or later for
    /// a confirming probe, which may legitimately still be waiting at a
    /// long step when an ordinary one would be given up.
    written_off: Instant,
}

/// Every field is scoped to the authorization epoch it belongs to. The
/// gate's epoch advances on every close, so a verdict or a repair budget of
/// a closed authorization is stale by construction and nothing here has to
/// be cleared when the gate closes (the discipline F-142 taught).
#[derive(Debug, Default)]
pub struct ProbeState {
    pub policy: ProbePolicy,
    /// The probe thread in flight, if any.
    in_flight: Option<Flight>,
    /// Answer the probe thread has landed and the next tick has not judged.
    ///
    /// One slot, by design. Probes do not overlap — one is in flight at a
    /// time — except after a written-off one answers late, and two answers
    /// landing inside the same tick window then keep the later only. What
    /// is lost that way can only make a confirmation slower, never sooner
    /// or false: a dropped answer is never judged, so it never joins a
    /// streak (ninth audit, F-165, recorded as accepted).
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
    /// The authorization and how many times its fault has come back from
    /// the confirming probe as only `slow` (F-173); not taken back within
    /// the authorization (F-179).
    slow: Option<(u64, u32)>,
    /// The authorization and time of the last re-send of the material —
    /// its own clock, so that a re-send neither spends nor delays a repair
    /// (F-166).
    repush_epoch: Option<u64>,
    last_repush: Option<Instant>,
    /// The authorization, the verdict and the count of probes in a row
    /// that said the same thing — the last judged one included.
    same: Option<(u64, GuestVerdict, u32)>,
}

impl ProbeState {
    /// The guest's verdict for authorization `epoch`, with its age.
    pub fn confirmed_for(&self, epoch: u64) -> Option<(GuestVerdict, Duration)> {
        if self.confirmed_epoch != Some(epoch) {
            return None;
        }
        self.confirmed.map(|(verdict, at)| (verdict, at.elapsed()))
    }

    /// Whether a route or tunnel repair may be issued now for
    /// authorization `epoch`.
    pub fn may_heal(&self, epoch: u64, now: Instant) -> bool {
        if self.heal_epoch != Some(epoch) {
            return true;
        }
        self.heals < self.policy.max_heals
            && self
                .last_heal
                .is_none_or(|t| now.duration_since(t) >= self.policy.heal_spacing)
    }

    /// Whether every route or tunnel repair authorization `epoch` was
    /// allowed has been issued.
    pub fn exhausted(&self, epoch: u64) -> bool {
        self.heal_epoch == Some(epoch) && self.heals >= self.policy.max_heals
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

    /// Whether missing material may be sent again now for authorization
    /// `epoch`: as often as the guest says it is missing, no closer
    /// together than repairs, and never budgeted — there is nothing to
    /// give up on, because the session user can take the file away again
    /// as easily as it did the first time (F-166).
    pub fn may_repush(&self, epoch: u64, now: Instant) -> bool {
        self.repush_epoch != Some(epoch)
            || self
                .last_repush
                .is_none_or(|t| now.duration_since(t) >= self.policy.heal_spacing)
    }

    fn repushed(&mut self, epoch: u64, now: Instant) {
        self.repush_epoch = Some(epoch);
        self.last_repush = Some(now);
    }

    /// Whether the last probe judged under authorization `epoch` said the
    /// route or the tunnel is broken — the state in which the next probe
    /// is sent in its confirming form.
    fn confirming(&self, epoch: u64) -> bool {
        self.same.is_some_and(|(said_epoch, verdict, _)| {
            said_epoch == epoch && fault_of(verdict).is_some_and(|(_, second)| second)
        })
    }

    /// How many times a fault of authorization `epoch` has come back from
    /// the confirming probe as only `slow`: counted from the start of that
    /// authorization and never taken back (F-173, F-179). Zero for an
    /// authorization that had none.
    pub fn slow_rounds(&self, epoch: u64) -> u32 {
        match self.slow {
            Some((at, rounds)) if at == epoch => rounds,
            _ => 0,
        }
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
            && self.in_flight.is_some_and(|f| f.epoch == observed.epoch)
        {
            self.in_flight = None;
        }
        // 旧代际发起的探测不说明本次授权的任何事。
        if let Some(observed) = taken.filter(|observed| observed.epoch == epoch) {
            self.confirmed = Some((observed.verdict, now));
            self.confirmed_epoch = Some(epoch);
            tick.judged = Some(observed.verdict);
            // 一次故障被复核成「挤」，记一轮；这次授权之内只增不减（F-179）：会话用户
            // 可以在普通探针来的时候放开核心，让它报「路由正常」——那样计数不再清零。
            // 要在 said_in_a_row 之前看：它一更新，「上一次说的是故障」就没了。
            let was_a_fault = self.confirming(epoch);
            if observed.verdict == GuestVerdict::Slow && was_a_fault {
                self.slow = Some((epoch, self.slow_rounds(epoch) + 1));
            }
            let said = self.said_in_a_row(epoch, observed.verdict);
            // 路由缺失 → 重起客体的出口核心；隧道不通 → 重新拉起反向隧道；
            // 材料缺失 → 重新下发。前两种要连着两次探针都这么说才动手，而且第二次
            // 等得更久：五秒内不成事、二十秒内成事的是「挤」，不是「坏」（F-160、
            // F-170）。前两种的次数用完了客体还这么说，就交给看门狗收闸，不再开着闸
            // 挂到硬上限（F-159）；材料重推不占这份次数，也没有收闸一说（F-166）。
            if let Some((fault, needs_a_second)) = fault_of(observed.verdict)
                && (said >= self.policy.confirm || !needs_a_second)
            {
                match fault {
                    Fault::Material => {
                        if self.may_repush(epoch, now) {
                            self.repushed(epoch, now);
                            // 修复之后的那次探针从修复这一刻起等，不是从上一次发射起：
                            // 节拍数的是发射以来的 tick，不归零的话，一次慢探针落地时
                            // 早已超过期限，下一个 tick 就又发出去，修复还来不及生效。
                            self.ticks = 0;
                            self.due = self.policy.after_heal;
                            tick.repush = true;
                        }
                    }
                    Fault::Route | Fault::Path => {
                        if self.may_heal(epoch, now) {
                            let policy = self.healed(epoch, now);
                            let restart = fault == Fault::Route;
                            self.ticks = 0;
                            self.due = if restart {
                                policy.after_restart
                            } else {
                                policy.after_heal
                            };
                            tick.restart = restart;
                            tick.retunnel = !restart;
                        } else if self.exhausted(epoch) {
                            tick.give_up = true;
                            tick.fault = Some(fault);
                        }
                    }
                }
            }
        }
        let free = self
            .in_flight
            .is_none_or(|f| f.epoch != epoch || now > f.written_off);
        if self.ticks >= self.due && free && host_ready {
            self.ticks = 0;
            self.due = self.policy.every;
            // 上一次探针说了路由或隧道坏了：这一次复核，每一步等得更久。挤和坏，
            // 只有等久一点才分得开（F-170）。
            tick.confirming = self.confirming(epoch);
            self.in_flight = Some(Flight {
                epoch,
                written_off: now
                    + if tick.confirming {
                        self.policy.stuck + 4 * self.policy.confirm_wait
                    } else {
                        self.policy.stuck
                    },
            });
            tick.launch = true;
        }
        tick
    }

    /// How many probes in a row, under authorization `epoch`, said
    /// `verdict` — the one just judged included. A probe of another
    /// authorization, or with another verdict, starts the count again.
    fn said_in_a_row(&mut self, epoch: u64, verdict: GuestVerdict) -> u32 {
        let said = match self.same {
            Some((said_epoch, said_verdict, said))
                if said_epoch == epoch && said_verdict == verdict =>
            {
                said.saturating_add(1)
            }
            _ => 1,
        };
        self.same = Some((epoch, verdict, said));
        said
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

    /// How the repair of authorization `epoch`'s fault stands. Nothing is
    /// said to be under way before it is: a fault that waits for its
    /// second probe is `Confirming`.
    pub fn repair_for(&self, epoch: u64) -> Repair {
        if self.exhausted(epoch) {
            Repair::Exhausted
        } else if self.same.is_some_and(|(said_epoch, verdict, said)| {
            said_epoch == epoch
                && said < self.policy.confirm
                && fault_of(verdict).is_some_and(|(_, second)| second)
        }) {
            Repair::Confirming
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
    /// How many times a fault came back from the confirming probe as only
    /// `slow` in this authorization (F-173, F-179).
    pub slow_rounds: u32,
}

/// The one place wire state is decided. Host facts come first and keep
/// their old meanings; the guest's word only refines the case where the host
/// alone used to say `Ready`:
///
/// - no answer for this authorization → still `Syncing`, never a hopeful
///   `Ready`;
/// - `Route`, fresh → `Ready`;
/// - `NoRoute` / `CoreDown` / `NoTunnel` → `Degraded`, saying which layer
///   is down and whether it is being confirmed, repaired or given up;
/// - `Slow` → `Degraded`: the guest gets out, only slowly; nothing is
///   being done about it — and after that has happened several times in a
///   row, the status says so, because the session user can bring it about
///   on purpose (F-173);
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
    // 客体到宿主的那一段：ssh 的反向隧道，或者（Linux 上的 vsock 形态）守护进程
    // 持有的桥。修复动的是哪一段，话就说哪一段（F-171）。
    let (transport, path) = if f.vsock {
        ("vsock 通路由 gate 守护进程持有", "vsock 通路")
    } else {
        ("ssh 反向隧道在运行", "反向隧道")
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
        // 不断言原因（F-173）：会话用户和探针同一个 uid，看得见探针的进程，可以平时
        // 停住核心、复核探针来的时候再放开，把人为的断网造成「挤」。话只说量到的：
        // 五秒内没走通、二十秒内才走通（F-180：「二十秒」是等的上限，不是等到的时长）。
        // 这次授权里这样的轮数够多，就把这个形状说出来，让业主自己判断；轮数只增不减，
        // 对手放开一次核心也压不下去（F-179）。
        GuestVerdict::Slow => health(
            WireState::Degraded,
            &if f.slow_rounds >= policy.slow_rounds {
                format!(
                    "通路反复很慢：这次允许联网以来累计 {} 次是探测五秒内没走通、二十秒内才走通。环境里没有在跑大下载的话，请检查是不是有进程在停住客体的出口核心；自动修复不介入，闸不收",
                    f.slow_rounds
                )
            } else {
                "客体经托管核心出网时断时续或很慢（探测五秒内没走通、二十秒内才走通）；可能是下载占满了通路，也可能是客体里的出口核心时断时续；自动修复不介入".to_owned()
            },
        ),
        GuestVerdict::NoRoute => match f.repair {
            Repair::Confirming => health(WireState::Degraded, "客体里的出口路由缺失，正在确认"),
            Repair::UnderWay => health(
                WireState::Degraded,
                "客体里的出口路由缺失，正在重起客体出口核心",
            ),
            Repair::Exhausted => health(
                WireState::Degraded,
                "客体里的出口路由缺失，自动修复未能恢复；请重启环境，仍未恢复则重建环境",
            ),
        },
        GuestVerdict::CoreDown => match f.repair {
            Repair::Confirming => health(
                WireState::Degraded,
                &format!("客体经{path}连不到托管核心（隧道、核心或出口节点不通），正在确认"),
            ),
            Repair::UnderWay => health(
                WireState::Degraded,
                &format!(
                    "客体经{path}连不到托管核心（隧道、核心或出口节点不通），正在重新拉起{path}"
                ),
            ),
            Repair::Exhausted => health(
                WireState::Degraded,
                &format!(
                    "客体经{path}连不到托管核心（隧道、核心或出口节点不通），重新拉起{path}没有用"
                ),
            ),
        },
        GuestVerdict::NoTunnel => match f.repair {
            Repair::Confirming => health(
                WireState::Degraded,
                &format!("客体里没有人接{path}的这一头，正在确认"),
            ),
            Repair::UnderWay => health(
                WireState::Degraded,
                &format!("客体里没有人接{path}的这一头，正在重新拉起{path}"),
            ),
            Repair::Exhausted => health(
                WireState::Degraded,
                &format!("客体里没有人接{path}的这一头，重新拉起{path}没有成功"),
            ),
        },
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
    /// Stop the host's end of the reverse tunnel; the watchdog raises it
    /// again on its next tick.
    pub retunnel: bool,
    /// Close the gate: every route or tunnel repair this authorization was
    /// allowed has been tried and the guest still says its way out is
    /// broken.
    pub give_up: bool,
    /// The fault every repair was spent on; means something only with
    /// `give_up`. The route's own repair restarts the guest's core, so a
    /// route that is still missing afterwards is not a network problem, and
    /// the close says which of the two it was (F-177).
    pub(crate) fault: Option<Fault>,
    /// Launch a probe.
    pub launch: bool,
    /// The probe to launch is the confirming one, which waits longer at
    /// each step (F-170). Means something only with `launch`.
    pub confirming: bool,
}

/// Reaches the guest as the session user. Split out so the watchdog's
/// probe can be replaced in tests, where there is no guest.
pub trait GuestExec: Send + Sync {
    /// Runs the probe. `confirming` sends the form of the script that
    /// waits longer at each step ([`probe_script`]).
    fn probe(&self, confirming: bool, budget: Duration) -> Result<String, String>;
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
    fn probe(&self, confirming: bool, budget: Duration) -> Result<String, String> {
        creance_vm::vm::guest_script_within(
            &self.profile,
            &self.instance,
            &probe_script(confirming),
            budget,
        )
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
            slow_rounds: 0,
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
            (GuestVerdict::Slow, WireState::Degraded),
            (GuestVerdict::CoreDown, WireState::Degraded),
            (GuestVerdict::NoTunnel, WireState::Degraded),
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
        assert!(seen["NoTunnel"].contains("反向隧道"));
        // F-170: a squeezed path is degraded and says that nothing is being done about it.
        assert!(seen["Slow"].contains("很慢"));
        assert!(seen["Slow"].contains("不介入"));
        assert!(!seen["Slow"].contains("正在"));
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
    fn a_fault_says_whether_it_is_being_confirmed_repaired_or_given_up() {
        let policy = ProbePolicy::default();
        let mut f = facts();
        // A route that is missing: confirmed, then the core is restarted.
        for (verdict, confirming, under_way, spent) in [
            (
                GuestVerdict::NoRoute,
                "正在确认",
                "正在重起客体出口核心",
                "未能恢复",
            ),
            (
                GuestVerdict::CoreDown,
                "正在确认",
                "正在重新拉起反向隧道",
                "没有用",
            ),
            (
                GuestVerdict::NoTunnel,
                "正在确认",
                "正在重新拉起反向隧道",
                "没有成功",
            ),
        ] {
            f.guest = Some((verdict, Duration::from_secs(1)));
            let details: Vec<(Repair, String)> =
                [Repair::Confirming, Repair::UnderWay, Repair::Exhausted]
                    .into_iter()
                    .map(|repair| {
                        f.repair = repair;
                        (repair, wire_health(&f, &policy).detail)
                    })
                    .collect();
            assert_eq!(state(&f), WireState::Degraded, "{verdict:?}");
            let detail = |repair: Repair| {
                details
                    .iter()
                    .find(|(at, _)| *at == repair)
                    .expect("asked for")
                    .1
                    .as_str()
            };
            assert!(
                detail(Repair::Confirming).contains(confirming),
                "{verdict:?}"
            );
            let under = detail(Repair::UnderWay);
            assert!(under.contains(under_way), "{verdict:?}: {under}");
            assert!(
                !under.contains("正在确认"),
                "a repair under way is not still being confirmed"
            );
            assert!(detail(Repair::Exhausted).contains(spent), "{verdict:?}");
        }
        // Missing material is sent again; there is nothing to confirm.
        f.guest = Some((GuestVerdict::NoMaterial, Duration::from_secs(1)));
        f.repair = Repair::Confirming;
        assert_eq!(state(&f), WireState::Syncing);
        // F-171: the repair is worded for the transport the host actually
        // runs. The vsock form has no reverse tunnel to raise again.
        f.guest = Some((GuestVerdict::CoreDown, Duration::from_secs(1)));
        f.vsock = true;
        f.repair = Repair::UnderWay;
        let under_way = wire_health(&f, &policy).detail;
        assert!(under_way.contains("正在重新拉起vsock 通路"), "{under_way}");
        assert!(!under_way.contains("反向隧道"), "{under_way}");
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
        assert_eq!(
            parse_verdict("creance-wire-probe v1 notunnel\n"),
            GuestVerdict::NoTunnel
        );
        assert_eq!(
            parse_verdict("creance-wire-probe v1 slow\n"),
            GuestVerdict::Slow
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

    /// F-177: the give-up carries the fault the repairs were spent on, so
    /// the close can tell a core that stayed broken after its restarts from
    /// a way out that is down.
    #[test]
    fn the_give_up_names_the_fault_it_was_spent_on() {
        let now = Instant::now();
        for (verdict, fault) in [
            (GuestVerdict::NoRoute, Fault::Route),
            (GuestVerdict::CoreDown, Fault::Path),
            (GuestVerdict::NoTunnel, Fault::Path),
        ] {
            let mut ps = ProbeState::default();
            // Every repair of this authorization is spent, spaced out, and
            // the guest has said the same thing once too often.
            ps.heal_epoch = Some(9);
            ps.heals = ps.policy.max_heals;
            ps.last_heal = Some(now - ps.policy.heal_spacing);
            ps.same = Some((9, verdict, ps.policy.confirm));
            ps.in_flight = Some(Flight {
                epoch: 9,
                written_off: now + Duration::from_secs(3600),
            });
            ps.land(Observed { epoch: 9, verdict });
            let tick = ps.tick(9, true, now);
            assert!(tick.give_up, "{verdict:?}");
            assert_eq!(tick.fault, Some(fault), "{verdict:?}");
            assert!(
                !tick.restart && !tick.retunnel,
                "nothing is repaired on the tick that gives up"
            );
        }
        // With a repair left the same answer repairs, and gives up on nothing.
        let mut ps = ProbeState::default();
        ps.same = Some((9, GuestVerdict::NoRoute, ps.policy.confirm));
        ps.in_flight = Some(Flight {
            epoch: 9,
            written_off: now + Duration::from_secs(3600),
        });
        ps.land(Observed {
            epoch: 9,
            verdict: GuestVerdict::NoRoute,
        });
        let tick = ps.tick(9, true, now);
        assert!(tick.restart && !tick.give_up);
        assert_eq!(tick.fault, None);
    }

    /// F-173. The confirming form can be brought about on purpose: the
    /// session user sees the probe's processes (same uid), keeps the core
    /// stopped while an ordinary probe runs and lets go of it for the long
    /// step. What comes out is `slow` every time — no repair, no close — so
    /// the status must stop blaming a download and name the shape instead.
    #[test]
    fn a_fault_that_keeps_coming_back_as_slow_is_counted_and_then_said() {
        let now = Instant::now();
        let policy = ProbePolicy::default();
        let mut ps = ProbeState::default();
        let mut f = facts();
        let health = |f: &WireFacts| wire_health(f, &policy).detail;
        for round in 1..=policy.slow_rounds {
            // An ordinary probe says the route is missing; the long one gets through.
            ps.land(Observed {
                epoch: 4,
                verdict: GuestVerdict::NoRoute,
            });
            ps.tick(4, true, now);
            assert!(ps.confirming(4), "the next probe is the long one");
            ps.land(Observed {
                epoch: 4,
                verdict: GuestVerdict::Slow,
            });
            let tick = ps.tick(4, true, now);
            assert!(!tick.restart && !tick.retunnel && !tick.give_up);
            assert_eq!(ps.slow_rounds(4), round);
            assert_eq!(ps.slow_rounds(5), 0, "the next authorization starts clean");
            f.guest = Some((GuestVerdict::Slow, Duration::from_secs(1)));
            f.slow_rounds = ps.slow_rounds(4);
            let detail = health(&f);
            assert!(detail.contains("不介入"), "{detail}");
            assert!(
                !detail.contains("多半是下载"),
                "no cause is asserted: {detail}"
            );
            // F-180: said as measured. The twenty seconds are how long the
            // probe was willing to wait, not how long it waited.
            assert!(
                detail.contains("五秒内没走通、二十秒内才走通"),
                "round {round}: {detail}"
            );
            assert!(!detail.contains("二十秒左右"), "round {round}: {detail}");
            assert!(detail.len() <= 260, "round {round}: {} bytes", detail.len());
            if round < policy.slow_rounds {
                assert!(detail.contains("时断时续"), "round {round}: {detail}");
                assert!(!detail.contains("反复很慢"), "round {round}: {detail}");
            } else {
                assert!(
                    detail.contains("反复很慢") && detail.contains("停住客体的出口核心"),
                    "round {round}: {detail}"
                );
                assert!(!detail.contains("时断时续"), "round {round}: {detail}");
            }
        }
        // F-179. The session user can let go of the core while an ordinary
        // probe runs, so that it says `Route`, and then keep stopping it
        // again. The count used to start over at that, and the shape was
        // never named; now a round is not taken back in this authorization.
        // Keeping the count down takes a path that answers in the short wait
        // every time — a path that works.
        ps.land(Observed {
            epoch: 4,
            verdict: GuestVerdict::Route,
        });
        ps.tick(4, true, now);
        assert_eq!(
            ps.slow_rounds(4),
            policy.slow_rounds,
            "a path that answered once takes no round back"
        );
        // `slow` twice with no fault in between is one long download, not
        // the shape: only a fault answered by `slow` is a round.
        ps.land(Observed {
            epoch: 4,
            verdict: GuestVerdict::Slow,
        });
        ps.tick(4, true, now);
        ps.land(Observed {
            epoch: 4,
            verdict: GuestVerdict::Slow,
        });
        ps.tick(4, true, now);
        assert_eq!(ps.slow_rounds(4), policy.slow_rounds, "no fault, no round");
        // The next round after that attempt is the fourth, and still named.
        ps.land(Observed {
            epoch: 4,
            verdict: GuestVerdict::NoRoute,
        });
        ps.tick(4, true, now);
        ps.land(Observed {
            epoch: 4,
            verdict: GuestVerdict::Slow,
        });
        ps.tick(4, true, now);
        assert_eq!(ps.slow_rounds(4), policy.slow_rounds + 1);
        f.slow_rounds = ps.slow_rounds(4);
        let detail = health(&f);
        assert!(detail.contains("累计 4 次"), "{detail}");
        assert!(detail.contains("反复很慢"), "{detail}");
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
        // Each signal of the repair must name the core's process exactly
        // and keep it to the caller's own processes — the polite one and
        // the one after it (F-167), in that order.
        assert_eq!(
            RESTART_SCRIPT.matches("pkill").count(),
            2,
            "polite first, then sure"
        );
        let polite = RESTART_SCRIPT
            .find("pkill -x -u \"$(id -u)\" creance-egress")
            .expect("the polite signal");
        let sure = RESTART_SCRIPT
            .find("pkill -KILL -x -u \"$(id -u)\" creance-egress")
            .expect("the signal no stopped process keeps out");
        assert!(polite < sure, "{}", RESTART_SCRIPT);
        assert!(
            RESTART_SCRIPT[polite..sure].contains("\nsleep 2\n"),
            "the core gets time to leave on its own: {}",
            RESTART_SCRIPT
        );
        assert!(
            RESTART_SCRIPT.trim_end().ends_with("exit 0"),
            "the repair never fails: {}",
            RESTART_SCRIPT
        );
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
        assert!(
            PROBE_SCRIPT.contains("if [ \"$routed\" != 0 ]; then\n  code=$(data_plane \"$SHORT\")")
        );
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

    /// The probe's tunnel step and everything that follows it, as the
    /// script spells them.
    fn tunnel_tail() -> &'static str {
        &PROBE_SCRIPT[PROBE_SCRIPT
            .find("tunnel_step() {")
            .expect("the tunnel step")..]
    }

    /// Runs the tunnel step under each shell the product meets: the host's
    /// `/bin/sh` in a test, dash in the guest. The script's own waits are
    /// cut to one and three seconds. Answers the verdict line and how long
    /// the script took.
    fn tunnel_verdicts(tail: &str, port: u16, confirming: bool) -> Vec<(String, Duration)> {
        ["/bin/sh", "/bin/dash"]
            .into_iter()
            .map(|shell| {
                let script = format!(
                    "say() {{ echo \"creance-wire-probe v1 $1\"; exit 0; }}\nPORT={port}\nAUTH=stand-in\nSHORT=1 LONG=4\nCREANCE_PROBE_CONFIRM={}\n{tail}",
                    if confirming { "1" } else { "" }
                );
                let began = Instant::now();
                let out = std::process::Command::new(shell)
                    .arg("-c")
                    .arg(&script)
                    .env("HOME", std::env::temp_dir())
                    .output()
                    .unwrap();
                assert!(
                    out.status.success(),
                    "{shell}: {:?} / {:?}",
                    out.stdout,
                    out.stderr
                );
                (
                    String::from_utf8_lossy(&out.stdout).into_owned(),
                    began.elapsed(),
                )
            })
            .collect()
    }

    #[test]
    fn the_tunnels_port_refusing_is_told_apart_from_a_path_that_waits() {
        // F-159: the tunnel step used to have one answer for everything
        // that was not a route. The real step is run here against two
        // loopback stand-ins: a port nothing listens on (the tunnel is gone
        // at the guest's end) and a listener that takes the connection and
        // never answers (a wedged path). A listener that cuts the
        // connection at once is not a third case: whether curl then says 7
        // or 97 depends on a race, and the two are repaired alike.
        //
        // F-170: in the confirming form a step that only waited is tried
        // once more, longer; one that was refused at once is not — nothing
        // is squeezed about a closed port.
        let tail = tunnel_tail();
        // A port that was listening a moment ago and is not any more — the
        // listener is dropped before the step runs, so the connection is
        // refused, not merely left waiting.
        let dead = {
            let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = held.local_addr().unwrap().port();
            drop(held);
            port
        };
        for confirming in [false, true] {
            for (verdict, took) in tunnel_verdicts(tail, dead, confirming) {
                assert_eq!(
                    verdict, "creance-wire-probe v1 notunnel\n",
                    "confirming = {confirming}: a port that refuses is the tunnel not serving at the guest's end"
                );
                assert!(
                    took < Duration::from_millis(2500),
                    "confirming = {confirming}: a refused port was waited on: {took:?}"
                );
            }
        }
        let silent = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        silent.set_nonblocking(true).unwrap();
        // Takes every connection and says nothing, until the test is done
        // with it; it ends by its deadline if nothing ever comes.
        let silent_port = silent.local_addr().unwrap().port();
        let stop = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
        let taker = {
            let stop = stop.clone();
            std::thread::spawn(move || {
                let held = std::sync::Arc::new(std::sync::Mutex::new(Vec::new()));
                let deadline = Instant::now() + Duration::from_secs(30);
                while !stop.load(std::sync::atomic::Ordering::SeqCst) && Instant::now() < deadline {
                    match silent.accept() {
                        Ok((stream, _)) => held.lock().unwrap().push(stream),
                        Err(_) => std::thread::sleep(Duration::from_millis(5)),
                    }
                }
            })
        };
        let ordinary = tunnel_verdicts(tail, silent_port, false);
        let long = tunnel_verdicts(tail, silent_port, true);
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        for (verdict, took) in ordinary {
            assert_eq!(
                verdict, "creance-wire-probe v1 coredown\n",
                "a path that only waits is not the tunnel gone"
            );
            assert!(
                took >= Duration::from_secs(1) && took < Duration::from_millis(2500),
                "the ordinary step waits out its own time and no longer: {took:?}"
            );
        }
        for (verdict, took) in long {
            assert_eq!(verdict, "creance-wire-probe v1 coredown\n");
            assert!(
                took >= Duration::from_secs(5) && took < Duration::from_millis(7500),
                "the confirming form waits the short step and then the long one: {took:?}"
            );
        }
        taker.join().unwrap();
    }

    /// A SOCKS5 stand-in on loopback: takes every connection, answers
    /// curl's greeting and its CONNECT, and `late` later answers the plain
    /// HTTP request as the origin would. Only as much of the protocol as
    /// curl needs — what it stands in for is a path that works, only
    /// slowly. Ends when told to, or by its deadline.
    fn slow_socks(
        late: Duration,
    ) -> (
        u16,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<usize>,
    ) {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let taken = std::sync::Arc::new(AtomicUsize::new(0));
        let thread = {
            let (stop, taken) = (stop.clone(), taken.clone());
            std::thread::spawn(move || {
                listener.set_nonblocking(true).unwrap();
                let deadline = Instant::now() + Duration::from_secs(40);
                while !stop.load(Ordering::SeqCst) && Instant::now() < deadline {
                    let mut stream = match listener.accept() {
                        Ok((stream, _)) => stream,
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                    };
                    taken.fetch_add(1, Ordering::SeqCst);
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                    let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                    // The greeting: version, how many methods, the methods.
                    let mut head = [0u8; 2];
                    if stream.read_exact(&mut head).is_err() || head[0] != 5 {
                        continue;
                    }
                    let mut methods = vec![0u8; head[1] as usize];
                    let _ = stream.read_exact(&mut methods);
                    // No authentication, whichever curl offered.
                    if stream.write_all(&[5, 0]).is_err() {
                        continue;
                    }
                    // The request: version, command, reserved, address type.
                    let mut request = [0u8; 4];
                    if stream.read_exact(&mut request).is_err() {
                        continue;
                    }
                    let address = match request[3] {
                        1 => 4,
                        4 => 16,
                        3 => {
                            let mut len = [0u8];
                            let _ = stream.read_exact(&mut len);
                            len[0] as usize
                        }
                        _ => continue,
                    };
                    let mut rest = vec![0u8; address + 2];
                    if stream.read_exact(&mut rest).is_err() {
                        continue;
                    }
                    if stream.write_all(&[5, 0, 0, 1, 0, 0, 0, 0, 0, 0]).is_err() {
                        continue;
                    }
                    // Connected: the origin answers, only later.
                    std::thread::sleep(late);
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    );
                }
                taken.load(Ordering::SeqCst)
            })
        };
        (port, stop, thread)
    }

    /// A plain HTTP stand-in on loopback: takes every connection, reads
    /// the request, and `late` later answers 200. Ends when told to, or by
    /// its deadline. Answers how many requests it served.
    fn plain_http(
        late: Duration,
    ) -> (
        u16,
        std::sync::Arc<std::sync::atomic::AtomicBool>,
        std::thread::JoinHandle<usize>,
    ) {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let stop = std::sync::Arc::new(AtomicBool::new(false));
        let served = std::sync::Arc::new(AtomicUsize::new(0));
        let thread = {
            let (stop, served) = (stop.clone(), served.clone());
            std::thread::spawn(move || {
                listener.set_nonblocking(true).unwrap();
                let deadline = Instant::now() + Duration::from_secs(40);
                while !stop.load(Ordering::SeqCst) && Instant::now() < deadline {
                    let mut stream = match listener.accept() {
                        Ok((stream, _)) => stream,
                        Err(_) => {
                            std::thread::sleep(Duration::from_millis(5));
                            continue;
                        }
                    };
                    served.fetch_add(1, Ordering::SeqCst);
                    let _ = stream.set_nonblocking(false);
                    let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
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
                    std::thread::sleep(late);
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\nok",
                    );
                }
                served.load(Ordering::SeqCst)
            })
        };
        (port, stop, thread)
    }

    #[test]
    fn a_data_plane_that_answers_only_slowly_is_squeezed_not_broken() {
        // F-170, executed: the data-plane half of the real script — its
        // function and the lines that judge it — with the trace URL pointed
        // at stand-ins on loopback. The short wait is one second here, the
        // long one four. A path that answers at once is `route` in either
        // form; one that answers only in 1.5 seconds is nothing to the
        // ordinary probe and `slow` to the confirming one; a dead port is
        // nothing to both. "Nothing" is the script falling through to its
        // tunnel step, which this half ends before.
        let head = &PROBE_SCRIPT[PROBE_SCRIPT.find("data_plane() {").unwrap()
            ..PROBE_SCRIPT.find("# 经隧道的一步").unwrap()];
        assert!(head.contains("say slow"), "{}", head);
        const FELL: &str = "creance-wire-probe v1 fell-through";
        let ask = |port: u16, confirming: bool| {
            let head = head.replace(
                "https://1.1.1.1/cdn-cgi/trace",
                &format!("http://127.0.0.1:{port}/trace"),
            );
            ["/bin/sh", "/bin/dash"]
                .into_iter()
                .map(|shell| {
                    let script = format!(
                        "say() {{ echo \"creance-wire-probe v1 $1\"; exit 0; }}\nrouted=1\nSHORT=1 LONG=4\nCREANCE_PROBE_CONFIRM={}\n{head}\necho \"{FELL}\"\nexit 0\n",
                        if confirming { "1" } else { "" }
                    );
                    let out = std::process::Command::new(shell)
                        .arg("-c")
                        .arg(&script)
                        .env("HOME", std::env::temp_dir())
                        .output()
                        .unwrap();
                    assert!(
                        out.status.success(),
                        "{shell}: {:?} / {:?}",
                        out.stdout,
                        out.stderr
                    );
                    String::from_utf8_lossy(&out.stdout).into_owned()
                })
                .collect::<Vec<_>>()
        };
        // A port nothing listens on.
        let dead = {
            let held = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
            let port = held.local_addr().unwrap().port();
            drop(held);
            port
        };
        for confirming in [false, true] {
            assert_eq!(ask(dead, confirming), vec![format!("{FELL}\n"); 2]);
        }
        // Answers at once: fine, in either form.
        let (port, stop, served) = plain_http(Duration::ZERO);
        for confirming in [false, true] {
            assert_eq!(
                ask(port, confirming),
                vec!["creance-wire-probe v1 route\n"; 2],
                "confirming = {confirming}"
            );
        }
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(served.join().unwrap() >= 4);
        // Answers only slowly.
        let (port, stop, served) = plain_http(Duration::from_millis(1500));
        assert_eq!(ask(port, false), vec![format!("{FELL}\n"); 2]);
        assert_eq!(
            ask(port, true),
            vec!["creance-wire-probe v1 slow\n"; 2],
            "a path that answers only slowly is squeezed, not broken"
        );
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(served.join().unwrap() >= 3);
    }

    #[test]
    fn a_path_that_answers_only_slowly_is_squeezed_not_broken() {
        // F-170, executed. The real tunnel step against a stand-in that
        // answers — 1.5 seconds in, where the short wait is one second and
        // the long one four. The ordinary form gives up on it and says
        // what it always said; the confirming form tries again, gets
        // through, and says `slow`, on which nothing is repaired. Before,
        // two such probes in a row raised the tunnel again and cut the
        // very download that squeezed the path.
        let tail = tunnel_tail().replace(
            "https://1.1.1.1/cdn-cgi/trace",
            "http://stand-in.invalid/trace",
        );
        let (port, stop, served) = slow_socks(Duration::from_millis(1500));
        let run = |port: u16, confirming: bool, short: u64, long: u64| {
            ["/bin/sh", "/bin/dash"]
                .into_iter()
                .map(|shell| {
                    let script = format!(
                        "say() {{ echo \"creance-wire-probe v1 $1\"; exit 0; }}\nPORT={port}\nAUTH=stand-in\nSHORT={short} LONG={long}\nCREANCE_PROBE_CONFIRM={}\n{tail}",
                        if confirming { "1" } else { "" }
                    );
                    let out = std::process::Command::new(shell)
                        .arg("-c")
                        .arg(&script)
                        .env("HOME", std::env::temp_dir())
                        .output()
                        .unwrap();
                    assert!(
                        out.status.success(),
                        "{shell}: {:?} / {:?}",
                        out.stdout,
                        out.stderr
                    );
                    String::from_utf8_lossy(&out.stdout).into_owned()
                })
                .collect::<Vec<_>>()
        };
        // That the stand-in does answer, if only the step waits long
        // enough: the ordinary form with the long wait gets through.
        let patient = run(port, false, 4, 4);
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let _ = served.join();
        for verdict in &patient {
            assert_eq!(
                verdict, "creance-wire-probe v1 noroute\n",
                "the stand-in does not answer"
            );
        }

        let (port, stop, served) = slow_socks(Duration::from_millis(1500));
        let ordinary = run(port, false, 1, 4);
        let long = run(port, true, 1, 4);
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        let taken = served.join().unwrap();
        for verdict in ordinary {
            assert_eq!(
                verdict, "creance-wire-probe v1 coredown\n",
                "within its short wait the path reads as down — that is the squeeze"
            );
        }
        for verdict in long {
            assert_eq!(
                verdict, "creance-wire-probe v1 slow\n",
                "a path that answers only slowly is squeezed, not broken"
            );
        }
        assert!(
            taken >= 4,
            "the confirming form did not try the step again: {taken} connections"
        );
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
            .split("curl ")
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
            // The step's own wait is a parameter of the step.
            .arg(format!(
                "curl {} http://127.0.0.1:{port}/",
                options.replace("-m \"$1\"", "-m 5")
            ))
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
            "curl -q --noproxy '*' -s -m \"$1\" -o /dev/null -w '%{http_code}' https://1.1.1.1/cdn-cgi/trace"
        ));
        assert!(PROBE_SCRIPT.contains("curl -q -s -m \"$1\" --config /dev/fd/3"));
        // The three answers of the tunnel step, by curl's own status.
        assert!(PROBE_SCRIPT.contains(
            "case $rc in\n  0) say noroute ;;\n  7) say notunnel ;;\n  *) say coredown ;;\nesac\n"
        ));
        // The confirming form (F-170) is one line of the host's, read by a
        // script that never sets it itself.
        assert!(PROBE_SCRIPT.contains("SHORT=5 LONG=20\n"));
        assert!(
            !PROBE_SCRIPT.contains("WAIT="),
            "one wait per form is gone: short first, long to confirm"
        );
        // Each step runs short, and long only in the confirming form.
        assert_eq!(
            PROBE_SCRIPT.matches("data_plane \"$").count(),
            2,
            "the data plane's short step and its long one"
        );
        assert!(PROBE_SCRIPT.contains(
            "  code=$(data_plane \"$SHORT\")\n  if [ \"$code\" = 200 ]; then say route; fi\n"
        ));
        assert!(
            PROBE_SCRIPT.contains(
                "    code=$(data_plane \"$LONG\")\n    [ \"$code\" = 200 ] && say slow\n"
            )
        );
        assert!(!PROBE_SCRIPT.contains("\nCREANCE_PROBE_CONFIRM=1\n"));
        assert_eq!(
            PROBE_SCRIPT.matches("tunnel_step \"$").count(),
            2,
            "the short step, and the long one in the confirming form only"
        );
        assert!(PROBE_SCRIPT.contains(
            "if [ \"$CREANCE_PROBE_CONFIRM\" = 1 ]; then\n  tunnel_step \"$LONG\"\n  rc=$?\n"
        ));
        assert!(PROBE_SCRIPT.contains("  [ \"$rc\" = 0 ] && say slow\n"));
    }

    #[test]
    fn the_confirming_probe_is_the_script_with_the_hosts_line_behind_the_preamble() {
        // F-170. The form that waits longer differs from the ordinary one
        // by exactly one line, and it stands behind the PATH preamble —
        // the script still begins with the preamble, so no program is ever
        // looked up before PATH is the administrator's.
        assert_eq!(probe_script(false), PROBE_SCRIPT);
        let preamble = creance_vm::toolchain::TRUSTED_PATH_PREAMBLE;
        let line = "CREANCE_PROBE_CONFIRM=1\n";
        let long = probe_script(true);
        assert!(long.starts_with(&format!("{preamble}{line}")), "{long}");
        assert_eq!(
            &long[preamble.len() + line.len()..],
            &PROBE_SCRIPT[preamble.len()..],
            "nothing else differs"
        );
        assert_eq!(long.matches(line).count(), 1, "{long}");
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

        // Its own answer is judged. One probe saying the route is missing
        // is not enough to restart anything (F-160); the second is, and
        // the next probe then follows the repair cadence.
        ps.land(Observed {
            epoch: 1,
            verdict: GuestVerdict::NoRoute,
        });
        let t = ps.tick(1, true, now + Duration::from_millis(1500));
        assert_eq!(t.judged, Some(GuestVerdict::NoRoute));
        assert!(
            !t.restart && !t.retunnel && !t.repush && !t.give_up,
            "one probe does not restart the core"
        );
        assert_eq!(ps.repair_for(1), Repair::Confirming);
        ps.land(Observed {
            epoch: 1,
            verdict: GuestVerdict::NoRoute,
        });
        let t = ps.tick(1, true, now + Duration::from_secs(2));
        assert!(t.restart && !t.retunnel && !t.repush);
        assert_eq!(ps.due, ps.policy.after_restart);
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

    /// Lands `verdict` for `epoch` and runs the tick that judges it.
    fn judge(ps: &mut ProbeState, epoch: u64, verdict: GuestVerdict, at: Instant) -> Tick {
        ps.land(Observed { epoch, verdict });
        ps.tick(epoch, true, at)
    }

    #[test]
    fn one_probe_saying_broken_touches_nothing() {
        // F-160: each probe step allows five seconds, and a download in
        // flight can squeeze a healthy path past them. A repair follows
        // two probes in a row that say the same thing is broken.
        let mut ps = ProbeState::default();
        let now = Instant::now();
        let mut at = now;
        for verdict in [
            GuestVerdict::NoRoute,
            GuestVerdict::Route,
            GuestVerdict::NoRoute,
            GuestVerdict::CoreDown,
            GuestVerdict::NoRoute,
            GuestVerdict::NoTunnel,
            GuestVerdict::CoreDown,
        ] {
            at += Duration::from_secs(15);
            let t = judge(&mut ps, 0, verdict, at);
            assert_eq!(t.judged, Some(verdict));
            assert!(
                !t.restart && !t.retunnel && !t.repush && !t.give_up,
                "{verdict:?} after another verdict must not be repaired"
            );
        }
        assert!(ps.may_heal(0, at), "nothing was spent on a lone verdict");
        // The same fault twice in a row: repaired, once.
        at += Duration::from_secs(15);
        let t = judge(&mut ps, 0, GuestVerdict::CoreDown, at);
        assert!(
            t.retunnel && !t.restart && !t.repush,
            "the tunnel path is repaired by raising the tunnel again"
        );
        assert_eq!(ps.repair_for(0), Repair::UnderWay);
        // The cadence after a repair is the one that gives the repair time.
        assert_eq!(ps.due, ps.policy.after_heal);
        // Missing material is a look at a file: one probe is enough.
        at += Duration::from_secs(20);
        let t = judge(&mut ps, 0, GuestVerdict::NoMaterial, at);
        assert!(t.repush && !t.restart && !t.retunnel, "sent again at once");
        // A route that is missing restarts the guest's core, never the
        // tunnel; a tunnel that is down is the other way round.
        at += Duration::from_secs(20);
        judge(&mut ps, 0, GuestVerdict::NoRoute, at);
        at += Duration::from_secs(20);
        let t = judge(&mut ps, 0, GuestVerdict::NoRoute, at);
        assert!(t.restart && !t.retunnel && !t.repush);
    }

    #[test]
    fn a_verdict_of_the_authorization_before_counts_for_no_streak() {
        let mut ps = ProbeState::default();
        ps.policy.every = 1;
        let now = Instant::now();
        let t = judge(&mut ps, 3, GuestVerdict::NoRoute, now);
        assert!(
            t.launch && t.confirming,
            "under the authorization that said it, the next probe is the long one"
        );
        // The authorization closed; its one verdict does not make half a
        // confirmation for the next one, nor does its long probe follow it
        // into the next one's first.
        let t = ps.tick(4, true, now + Duration::from_millis(500));
        assert!(
            t.launch && !t.confirming,
            "the next authorization starts with the ordinary probe"
        );
        let t = judge(
            &mut ps,
            4,
            GuestVerdict::NoRoute,
            now + Duration::from_secs(1),
        );
        assert!(!t.restart, "a streak does not cross an authorization");
        assert!(t.launch && t.confirming);
        assert_eq!(ps.repair_for(4), Repair::Confirming);
        let t = judge(
            &mut ps,
            4,
            GuestVerdict::NoRoute,
            now + Duration::from_secs(2),
        );
        assert!(t.restart);
    }

    #[test]
    fn repairs_spent_and_still_broken_the_watchdog_is_told_to_give_up() {
        // F-159: the gate used to stay open over a guest that could not
        // get out, with nothing left to try, until the hard cap.
        let mut ps = ProbeState::default();
        ps.policy.max_heals = 1;
        ps.policy.heal_spacing = Duration::ZERO;
        let now = Instant::now();
        judge(&mut ps, 0, GuestVerdict::NoRoute, now);
        judge(&mut ps, 0, GuestVerdict::NoRoute, now);
        assert!(ps.exhausted(0), "the one repair this authorization gets");
        assert_eq!(ps.repair_for(0), Repair::Exhausted);
        // A lone verdict of the next fault is not enough to close on.
        let t = judge(&mut ps, 0, GuestVerdict::CoreDown, now);
        assert!(!t.give_up, "one probe closes nothing");
        let t = judge(&mut ps, 0, GuestVerdict::CoreDown, now);
        assert!(
            t.give_up && !t.restart && !t.retunnel && !t.repush,
            "nothing left to try and the guest still says broken"
        );
        // Too soon for the next repair is not the same as no repairs left.
        let mut ps = ProbeState::default();
        ps.policy.heal_spacing = Duration::from_secs(60);
        judge(&mut ps, 0, GuestVerdict::NoRoute, now);
        let t = judge(&mut ps, 0, GuestVerdict::NoRoute, now);
        assert!(t.restart);
        assert!(!ps.may_heal(0, now), "the next repair has to wait");
        let t = judge(&mut ps, 0, GuestVerdict::NoRoute, now);
        assert!(
            !t.give_up && !t.restart,
            "a repair that is merely not due yet closes nothing"
        );
        // The next authorization starts with its own budget: its first
        // confirmed fault is repaired, not given up on.
        let t = judge(&mut ps, 1, GuestVerdict::NoRoute, now);
        assert!(!t.give_up);
        let t = judge(&mut ps, 1, GuestVerdict::NoRoute, now);
        assert!(t.restart && !t.give_up);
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
    #[test]
    fn a_squeezed_path_is_no_fault_and_the_probe_after_a_fault_waits_longer() {
        // F-170. Each probe step used to allow five seconds, and a download
        // in flight pushed both past them for as long as it ran: two probes
        // in a row then said `coredown`, and every such pair raised the
        // tunnel again — three pairs closed the gate. Now the probe after
        // a fault verdict is the long one, and a path it gets through is
        // `Slow`: no fault, no repair, and the end of any streak. The
        // cadence here is one probe per tick, so a launch is the tick's.
        let mut ps = ProbeState::default();
        ps.policy.every = 1;
        ps.policy.after_heal = 1;
        ps.policy.after_restart = 1;
        let mut at = Instant::now();
        // The first probe of an authorization is the ordinary one.
        let t = ps.tick(0, true, at);
        assert!(t.launch && !t.confirming);
        // In flight: nothing else is launched.
        at += Duration::from_secs(5);
        assert!(!ps.tick(0, true, at).launch);

        at += Duration::from_secs(5);
        let t = judge(&mut ps, 0, GuestVerdict::CoreDown, at);
        assert_eq!(t.judged, Some(GuestVerdict::CoreDown));
        assert!(!t.retunnel && !t.give_up, "one word");
        assert_eq!(ps.repair_for(0), Repair::Confirming);
        assert!(
            t.launch && t.confirming,
            "the probe after a fault verdict must be the long one"
        );

        // It gets through: squeezed, not broken.
        at += Duration::from_secs(10);
        let t = judge(&mut ps, 0, GuestVerdict::Slow, at);
        assert_eq!(t.judged, Some(GuestVerdict::Slow));
        assert!(
            !t.retunnel && !t.restart && !t.repush && !t.give_up,
            "a squeezed path is repaired like a broken one"
        );
        assert!(ps.may_heal(0, at), "a squeezed path spent a repair");
        assert!(
            t.launch && !t.confirming,
            "after `Slow` the ordinary probe is back"
        );
        // Said twice in a row, it is still no fault.
        at += Duration::from_secs(10);
        let t = judge(&mut ps, 0, GuestVerdict::Slow, at);
        assert!(
            !t.retunnel && !t.restart && !t.repush && !t.give_up,
            "a squeezed path is a fault because it was slow twice"
        );
        assert!(t.launch && !t.confirming);

        // For as long as the download runs: a fault verdict, then `Slow`,
        // over and over. Never two fault verdicts in a row, so never a
        // repair, so never a gate closed over a working path.
        for round in 0..5 {
            at += Duration::from_secs(10);
            let t = judge(&mut ps, 0, GuestVerdict::CoreDown, at);
            assert!(
                !t.retunnel && !t.give_up,
                "round {round}: a streak reached across a squeezed path"
            );
            assert!(t.launch && t.confirming, "round {round}");
            at += Duration::from_secs(12);
            let t = judge(&mut ps, 0, GuestVerdict::Slow, at);
            assert!(!t.retunnel && !t.restart && !t.give_up, "round {round}");
            assert!(t.launch && !t.confirming, "round {round}");
        }
        assert!(
            ps.may_heal(0, at) && !ps.exhausted(0),
            "a squeezed path spent the repairs"
        );

        // A fault the long probe confirms too is repaired, and the probe
        // that follows the repair is the long one again: the last verdict
        // is still a fault's.
        at += Duration::from_secs(10);
        let t = judge(&mut ps, 0, GuestVerdict::CoreDown, at);
        assert!(!t.retunnel, "the first word after `Slow`");
        assert!(t.launch && t.confirming);
        at += Duration::from_secs(20);
        let t = judge(&mut ps, 0, GuestVerdict::CoreDown, at);
        assert!(t.retunnel && !t.give_up);
        assert!(!ps.exhausted(0), "one repair spent, of three");
        assert!(!t.launch, "a probe went out on the tick of the repair");
        // The wait after a repair is one tick in this policy, and what
        // follows it is still the long one: the last verdict is a fault's.
        at += Duration::from_secs(1);
        let t = ps.tick(0, true, at);
        assert!(
            t.launch && t.confirming,
            "the probe after a repair is still the long one"
        );
        // The guest says it is fine again: the ordinary probe from here.
        at += Duration::from_secs(5);
        let t = judge(&mut ps, 0, GuestVerdict::Route, at);
        assert!(t.launch && !t.confirming);
    }

    #[test]
    fn the_probe_after_a_repair_waits_from_the_repair_not_from_the_last_launch() {
        // The cadence counts ticks since the last launch. A slow probe —
        // the confirming one can take half a minute — has long passed the
        // wait by the time it lands, so without counting from the repair
        // the next probe went out on the very next tick, over a core that
        // was still being replaced (seen on the real machine, 2026-12-15:
        // it said `noroute` over two cores that had just come up, and the
        // gate gave up).
        let mut ps = ProbeState::default();
        ps.policy.every = 1;
        let now = Instant::now();
        let mut at = now;
        assert!(ps.tick(0, true, at).launch);
        at += Duration::from_secs(5);
        // The first fault verdict: the confirming probe follows at once.
        let t = judge(&mut ps, 0, GuestVerdict::NoRoute, at);
        assert!(t.launch && t.confirming && !t.restart);
        // It takes its time, then confirms: the core is restarted — and
        // nothing is asked on that tick.
        at += Duration::from_secs(30);
        let t = judge(&mut ps, 0, GuestVerdict::NoRoute, at);
        assert!(
            t.restart && !t.launch,
            "a probe went out on the tick of the repair"
        );
        let repaired = at;
        // Ticks are calls here: one short of the restart's wait, nothing…
        for _ in 1..ps.policy.after_restart {
            assert!(
                !ps.tick(0, true, repaired).launch,
                "asked before the restart had time to take effect"
            );
        }
        // …and then it is the long one, after the fault's verdict.
        let t = ps.tick(0, true, repaired);
        assert!(
            t.launch && t.confirming,
            "after the restart the long probe follows the fault's verdict"
        );
        assert_eq!(ps.due, ps.policy.every);

        // A tunnel raised again on the host is quick: the shorter wait,
        // from the repair as well.
        let mut ps = ProbeState::default();
        ps.policy.every = 1;
        let mut at = now;
        assert!(ps.tick(0, true, at).launch);
        at += Duration::from_secs(5);
        judge(&mut ps, 0, GuestVerdict::CoreDown, at);
        at += Duration::from_secs(30);
        let t = judge(&mut ps, 0, GuestVerdict::CoreDown, at);
        assert!(t.retunnel && !t.launch);
        let repaired = at;
        for _ in 1..ps.policy.after_heal {
            assert!(
                !ps.tick(0, true, repaired).launch,
                "asked before the raised tunnel had time to take effect"
            );
        }
        assert!(ps.tick(0, true, repaired).launch);
    }

    #[test]
    fn a_confirming_probe_is_written_off_only_once_it_can_no_longer_be_waiting() {
        // F-170. A probe is written off once it may be presumed lost. The
        // long one may legitimately take its two long steps and the short
        // one besides, so the ordinary moment is too early for it.
        let mut ps = ProbeState::default();
        ps.policy.every = 1;
        let now = Instant::now();
        assert!(ps.tick(0, true, now).launch);
        // Judged, and — the cadence being a probe a tick — the long probe
        // launched in that same tick.
        let launched = now + Duration::from_secs(5);
        let t = judge(&mut ps, 0, GuestVerdict::CoreDown, launched);
        assert!(t.launch && t.confirming);
        let stuck = ps.policy.stuck;
        let long = ps.policy.confirm_wait;
        assert!(
            !ps.tick(0, true, launched + stuck + Duration::from_millis(500))
                .launch,
            "written off while it may still be waiting at a long step"
        );
        assert!(!ps.tick(0, true, launched + stuck + 4 * long).launch);
        assert!(
            ps.tick(
                0,
                true,
                launched + stuck + 4 * long + Duration::from_millis(500)
            )
            .launch,
            "a long probe that never lands is written off too"
        );
        // What was written off may still answer, and its word counts — it
        // is this authorization's. It also frees the slot of the probe now
        // in flight, the two being told apart only by their authorization
        // (F-165, recorded as accepted): from here two may be in flight,
        // and of two answers landing in one tick window only the later is
        // judged. What that can cost is a confirmation that comes one
        // probe later; never one that comes sooner, or on one word.
        let late = launched + stuck * 3;
        let t = judge(&mut ps, 0, GuestVerdict::Route, late);
        assert_eq!(t.judged, Some(GuestVerdict::Route));
        assert!(t.launch, "the slot was freed by the late answer");
        ps.land(Observed {
            epoch: 0,
            verdict: GuestVerdict::NoRoute,
        });
        ps.land(Observed {
            epoch: 0,
            verdict: GuestVerdict::Route,
        });
        let t = ps.tick(0, true, late);
        assert_eq!(t.judged, Some(GuestVerdict::Route));
        assert!(!t.restart, "the answer that was dropped is not judged");
    }

    #[test]
    fn missing_material_is_sent_again_as_often_as_it_is_missing_and_never_gives_up() {
        // F-166. The re-send used to draw on the repairs' budget, and the
        // session user can take the file away again as easily as the first
        // time: four deletions closed the owner's gate. It has its own
        // clock now and no budget at all.
        let mut ps = ProbeState::default();
        ps.policy.max_heals = 1;
        ps.policy.heal_spacing = Duration::from_secs(20);
        ps.policy.every = 1;
        let mut at = Instant::now();
        let t = judge(&mut ps, 0, GuestVerdict::NoMaterial, at);
        assert!(t.repush && !t.give_up);
        // Missing material is no path fault: the probe that follows the
        // re-send is the ordinary one.
        let mut next = None;
        for _ in 0..=ps.policy.after_heal {
            let t = ps.tick(0, true, at);
            if t.launch {
                next = Some(t);
                break;
            }
        }
        assert!(
            next.is_some_and(|t| !t.confirming),
            "the long probe follows a missing material"
        );
        for nth in 2..=6 {
            at += Duration::from_secs(20);
            let t = judge(&mut ps, 0, GuestVerdict::NoMaterial, at);
            assert!(t.repush, "missing for the {nth}th time and not sent again");
            assert!(!t.give_up, "there is nothing to give up on");
        }
        assert!(
            ps.may_heal(0, at) && !ps.exhausted(0),
            "a re-send spent a repair"
        );
        // No closer together than repairs.
        at += Duration::from_secs(1);
        let t = judge(&mut ps, 0, GuestVerdict::NoMaterial, at);
        assert!(!t.repush, "sent again too soon after the last one");

        // The two clocks are apart: a re-send a second ago holds no repair
        // back.
        at += Duration::from_secs(19);
        let t = judge(&mut ps, 0, GuestVerdict::NoMaterial, at);
        assert!(t.repush);
        at += Duration::from_secs(1);
        let t = judge(&mut ps, 0, GuestVerdict::NoRoute, at);
        assert!(!t.restart, "one word");
        at += Duration::from_secs(1);
        let t = judge(&mut ps, 0, GuestVerdict::NoRoute, at);
        assert!(t.restart, "the re-send delayed the repair");

        // The repairs' budget is still the repairs': spent, and a route
        // that is still missing after it closes the gate (F-159) — while
        // the material goes on being sent.
        assert!(ps.exhausted(0));
        at += Duration::from_secs(20);
        let t = judge(&mut ps, 0, GuestVerdict::NoMaterial, at);
        assert!(
            t.repush && !t.give_up,
            "the repairs' budget closed onto the re-send"
        );
        at += Duration::from_secs(20);
        judge(&mut ps, 0, GuestVerdict::NoRoute, at);
        at += Duration::from_secs(20);
        let t = judge(&mut ps, 0, GuestVerdict::NoRoute, at);
        assert!(t.give_up, "a route nothing can repair still gives up");

        // The wait after a re-send counts from the re-send as well: with
        // many quiet ticks behind it, the re-send's own tick launches
        // nothing, and the next probe comes after the wait.
        let mut ps = ProbeState::default();
        ps.policy.every = 1;
        let now = Instant::now();
        for _ in 0..60 {
            let _ = ps.tick(0, true, now);
        }
        let t = judge(&mut ps, 0, GuestVerdict::NoMaterial, now);
        assert!(
            t.repush && !t.launch,
            "a probe went out on the tick of the re-send"
        );
        for _ in 1..ps.policy.after_heal {
            assert!(!ps.tick(0, true, now).launch);
        }
        let t = ps.tick(0, true, now);
        assert!(t.launch && !t.confirming);
    }

    #[test]
    fn the_restart_is_polite_first_and_then_sure() {
        // F-167, executed. `pkill` and `sleep` are stood in by ones that
        // write down what they were asked: what the repair is, is the
        // order of its signals — the polite one, two seconds, then the one
        // no stopped process keeps out — each naming the core exactly and
        // keeping to the caller's own processes. (That a SIGTERM stays
        // pending in a stopped process is the guest's kernel's business;
        // it was measured there on 2026-12-15.)
        let dir = scratch_home("restart");
        std::fs::create_dir_all(dir.join("bin")).unwrap();
        use std::os::unix::fs::PermissionsExt;
        for (name, what) in [("pkill", "pkill"), ("sleep", "sleep")] {
            let stand_in = dir.join("bin").join(name);
            std::fs::write(
                &stand_in,
                format!("#!/bin/sh\nprintf '{what} %s\\n' \"$*\" >> \"$CREANCE_TEST_LOG\"\n"),
            )
            .unwrap();
            std::fs::set_permissions(&stand_in, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        let log = dir.join("asked");
        for shell in ["/bin/sh", "/bin/dash"] {
            let _ = std::fs::remove_file(&log);
            let script = RESTART_SCRIPT.replacen(
                "PATH=/usr/local/sbin",
                &format!("PATH={}/bin:/usr/local/sbin", dir.display()),
                1,
            );
            assert_ne!(script, RESTART_SCRIPT, "the stand-ins were not put first");
            let out = std::process::Command::new(shell)
                .arg("-c")
                .arg(&script)
                .env("CREANCE_TEST_LOG", &log)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{shell}: the repair must never fail: {:?}",
                out.stderr
            );
            assert!(out.stdout.is_empty() && out.stderr.is_empty(), "{shell}");
            let asked = std::fs::read_to_string(&log).unwrap();
            let uid = users_id();
            assert_eq!(
                asked,
                format!(
                    "pkill -x -u {uid} creance-egress\nsleep 2\npkill -KILL -x -u {uid} creance-egress\n"
                ),
                "{shell}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The id of the user running the test, asked the way the script asks.
    fn users_id() -> u32 {
        let out = std::process::Command::new("/bin/sh")
            .args(["-c", "id -u"])
            .output()
            .unwrap();
        String::from_utf8_lossy(&out.stdout).trim().parse().unwrap()
    }
}
