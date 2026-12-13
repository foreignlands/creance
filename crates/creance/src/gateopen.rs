//! Evidence-driven gate-open flow shared by the CLI and the workbench.

use creance_gate::gate;
use creance_vm::config;

/// How long the flow waits for the guest to confirm its own route (F-144).
/// A healthy guest answers in about a second. One whose route has to be
/// repaired first needs about twelve: the guest core restarts five seconds
/// after it is asked to, and the next probe follows.
const WIRE_WAIT: std::time::Duration = std::time::Duration::from_secs(25);

/// How long a freshly spawned gate daemon gets to publish its record.
/// Starting up takes tens of milliseconds; a loaded machine takes longer.
const GATE_RECORD_WAIT: std::time::Duration = std::time::Duration::from_secs(5);

/// Polls `probe` until it answers, or `budget` runs out.
pub fn wait_for<T>(mut probe: impl FnMut() -> Option<T>, budget: std::time::Duration) -> Option<T> {
    let deadline = std::time::Instant::now() + budget;
    loop {
        if let Some(found) = probe() {
            return Some(found);
        }
        if std::time::Instant::now() >= deadline {
            return None;
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

/// Waits until the gate daemon answers over its record. `spawn_daemon`
/// returns once the process exists; the record the control protocol reads is
/// written a moment later by the daemon itself. The first gate-open with no
/// daemon alive — after a boot, or after `close_and_remove` retired it — is
/// exactly that case, and reading the record too early failed the whole flow
/// with a bare "No such file or directory (os error 2)". `up` hides this by
/// raising the daemon seconds before anything reads it.
fn wait_for_gate_record(instance_dir: &str) -> bool {
    wait_for(
        || {
            gate::GateClient::open(instance_dir)
                .and_then(|c| c.status())
                .ok()
        },
        GATE_RECORD_WAIT,
    )
    .is_some()
}

/// What a successful gate-open leaves behind: the gate's own line, and what
/// the wire looked like once the guest had its say. The two are reported
/// apart on purpose — an open gate means the HOST's evidence passed; whether
/// the environment can actually reach the network is the guest's to confirm.
#[derive(Debug)]
pub struct GateOpened {
    pub message: String,
    pub wire: gate::WireHealth,
}

impl GateOpened {
    /// The wire as one line, for humans.
    pub fn wire_line(&self) -> String {
        format!(
            "wire: {} — {}",
            wire_label(self.wire.state.clone()),
            self.wire.detail
        )
    }
}

fn wire_label(state: gate::WireState) -> &'static str {
    match state {
        gate::WireState::Off => "关闭",
        gate::WireState::Syncing => "同步中",
        gate::WireState::Ready => "就绪",
        gate::WireState::Degraded => "退化",
        gate::WireState::Unknown => "未知",
    }
}

/// Polls the gate until the wire is `Ready`, the gate is no longer open, or
/// `budget` runs out; returns the wire health seen last. `Ready` is the one
/// state that needs the guest itself to confirm, from inside, that a request
/// leaves through the managed core — the host's own facts (material marker,
/// tunnel pidfile, core listening) all stayed true over a guest with no way
/// out after an environment restart, which is what made "exit check passed"
/// a false success (F-144).
pub fn wait_for_wire(
    mut status: impl FnMut() -> Option<gate::GateStatus>,
    budget: std::time::Duration,
) -> gate::WireHealth {
    let deadline = std::time::Instant::now() + budget;
    let mut last = gate::WireHealth::default();
    // Polled at least once, whatever the budget: the wire is reported as it
    // is, never as a default.
    while let Some(current) = status() {
        last = current.wire;
        if last.state == gate::WireState::Ready
            || current.state != gate::GateState::Open
            || std::time::Instant::now() > deadline
        {
            return last;
        }
        std::thread::sleep(std::time::Duration::from_millis(250));
    }
    last
}

/// The evidence-driven gate-open flow, extracted (0.9.2) so the workbench
/// can open the wire through the exact path the CLI uses — before this the
/// serve layer had no way to open the gate at all, leaving workbench users
/// with a running core and a permanently closed wire.
///
/// `Err` still means the gate is not open. `Ok` means it is; read
/// [`GateOpened::wire`] before telling the user the environment works.
pub fn gate_open_flow(profile: &str, instance: &str) -> Result<GateOpened, String> {
    let instance_dir = creance_vm::paths::join(&creance_vm::vm::instances_root(profile), instance);
    // 0.5: a grant needs live exit evidence. Observe the exit through
    // the configured proxy, evaluate it against the anchor (plus the
    // mandatory mainland deny list), and only a Passed verdict opens
    // the wire — anything else stays closed with the reason.
    let cfg = config::load(&config::config_path())?;
    // F-042: the core's unix controller ignores the configured secret
    // (live-verified), so a flipped core (mode=direct, a MATCH,DIRECT
    // reload) would feed the evidence sample whatever the flipper
    // wants. Reconcile the running core against its generated config
    // first — a diverged core may not supply exit evidence.
    // F-050: a store that cannot be read is not a reason to skip the
    // reconciliation — corrupting sources.json used to blind both
    // checks at once. Gate-open is a safety-sensitive path: no store,
    // no evidence.
    match creance_proxy::load(profile) {
        Ok(store) => {
            if let Err(e) = creance_proxy::service::check_running(profile, &store) {
                return Err(format!(
                    "核心运行态已偏离配置（{e}），拒绝采样出口证据，外网保持关闭"
                ));
            }
        }
        Err(e) => return Err(format!("代理配置不可读，拒绝采样出口证据：{e}")),
    }
    let (location, corroborated) = match crate::evidence::observe_full(&cfg) {
        Ok(l) => l,
        Err(e) => return Err(format!("出口观测失败，外网保持关闭：{e}")),
    };
    // F-046: reconcile AGAIN after the sample — a core flipped inside
    // the check→observe window cannot have supplied the evidence. The
    // residual window shrinks to the milliseconds between sample and
    // this check.
    match creance_proxy::load(profile) {
        Ok(store) => {
            if let Err(e) = creance_proxy::service::check_running(profile, &store) {
                return Err(format!(
                    "核心运行态已偏离配置（{e}），拒绝采样出口证据，外网保持关闭"
                ));
            }
        }
        Err(e) => return Err(format!("代理配置不可读，拒绝采样出口证据：{e}")),
    }
    let (state, message) = cfg.exit_policy.evaluate(&location.ip, Some(&location));
    if state != creance_vm::exit_policy::State::Passed {
        return Err(format!(
            "出口证据未通过，外网保持关闭：{message}（实测出口 {} {}）",
            location.ip, location.country_code
        ));
    }
    // 四元组一致性（0.7.0）：出口国别已实测——persona 的
    // 时区/语言/locale 落在该地区 plausible 集之外即"US IP + 东八区 +
    // 中文"式穿帮，fail-closed。未登记国别无判词（unknown 不定罪）。
    if let Some(Err(reason)) = creance_vm::exit_policy::fingerprint_verdict(
        &location.country_code,
        &cfg.timezone,
        &cfg.locale,
        &cfg.browser_language,
    ) {
        return Err(format!(
            "出口指纹四元组穿帮，外网保持关闭：{reason}（实测出口 {} {}）",
            location.ip, location.country_code
        ));
    }
    // 时区跟随（0.7.x）：实测出口落地后，把该国的规范时区写进 guest
    // ~/.creance-tz——OAuth 通道启动浏览器时优先采用。best-effort：
    // 写不进去不否定这次观测本身。
    if cfg.timezone == "auto"
        && let Some(zone) = creance_vm::exit_policy::canonical_timezone(&location.country_code)
    {
        let _ = creance_vm::vm::guest_script(
            profile,
            instance,
            &format!("printf '%s\\n' '{zone}' > \"${{HOME:-/tmp}}/.creance-tz"),
        );
    }
    // close_and_remove retires the daemon together with its record. That
    // must not make the next gate-open depend on an undocumented extra
    // `up`: when the VM itself is alive, re-raise the daemon here through
    // the same spawn path up uses. A stopped VM gets a human error instead
    // of the record file's bare ENOENT.
    if !creance_vm::vm::instance_running(profile, instance) {
        return Err("环境未运行，无法开闸；请先 creance up".to_owned());
    }
    let port = creance_proxy::load(profile)
        .map(|store| store.port)
        .unwrap_or(creance_proxy::DEFAULT_PORT);
    gate::spawn_daemon(
        profile,
        instance,
        &config::config_path(),
        &instance_dir,
        port,
    )
    .map_err(|e| format!("gate daemon 恢复失败：{e}"))?;
    if !wait_for_gate_record(&instance_dir) {
        return Err("闸门守护进程没有及时就绪，请重试；仍然不行请先执行 creance up".to_owned());
    }
    let s = gate::open(
        &instance_dir,
        &crate::evidence::grant_checks_with(&location, corroborated),
    )?;
    // The gate is open; let the guest confirm its own route before saying so.
    let wire = wait_for_wire(
        || {
            gate::GateClient::open(&instance_dir)
                .and_then(|c| c.status())
                .ok()
        },
        WIRE_WAIT,
    );
    Ok(GateOpened {
        message: format!(
            "open (epoch {}，出口 {} {})",
            s.epoch, location.ip, location.country_code
        ),
        wire,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn status(state: gate::WireState, open: bool) -> gate::GateStatus {
        gate::GateStatus {
            state: if open {
                gate::GateState::Open
            } else {
                gate::GateState::Closed
            },
            reason: String::new(),
            run_id: "run".to_owned(),
            policy: gate::POLICY.to_owned(),
            epoch: 1,
            check_id: String::new(),
            opened_at: 0,
            lease_remaining_s: 0,
            open_for_s: 0,
            max_open_s: 0,
            counts: Default::default(),
            wire: gate::WireHealth {
                state,
                detail: "d".to_owned(),
            },
        }
    }

    #[test]
    fn the_wait_ends_on_ready_and_returns_it() {
        let wire = wait_for_wire(
            || Some(status(gate::WireState::Ready, true)),
            std::time::Duration::ZERO,
        );
        assert_eq!(wire.state, gate::WireState::Ready);
    }

    #[test]
    fn the_wait_does_not_settle_for_host_side_almost_ready() {
        // Syncing (guest has not answered) and Unknown (guest unreachable)
        // are not success: the wait runs out and reports them as they are.
        for state in [gate::WireState::Syncing, gate::WireState::Unknown] {
            let wire = wait_for_wire(
                || Some(status(state.clone(), true)),
                std::time::Duration::ZERO,
            );
            assert_eq!(wire.state, state);
        }
    }

    #[test]
    fn the_wait_follows_the_guest_from_unconfirmed_to_confirmed() {
        let mut answers = [
            status(gate::WireState::Syncing, true),
            status(gate::WireState::Degraded, true),
            status(gate::WireState::Ready, true),
        ]
        .into_iter();
        let wire = wait_for_wire(|| answers.next(), std::time::Duration::from_secs(5));
        assert_eq!(wire.state, gate::WireState::Ready);
    }

    #[test]
    fn the_wait_ends_when_the_gate_closes_under_it() {
        // A gate that closed while waiting (lease, fuse) is not a wire to
        // wait for: report Off and return at once.
        let started = std::time::Instant::now();
        let wire = wait_for_wire(
            || Some(status(gate::WireState::Off, false)),
            std::time::Duration::from_secs(30),
        );
        assert_eq!(wire.state, gate::WireState::Off);
        assert!(started.elapsed() < std::time::Duration::from_secs(5));
        // A vanished gate either.
        let wire = wait_for_wire(|| None, std::time::Duration::from_secs(30));
        assert_eq!(wire.state, gate::WireState::Unknown);
    }

    #[test]
    fn the_wire_line_says_what_the_guest_said() {
        let opened = GateOpened {
            message: "open (epoch 1)".to_owned(),
            wire: gate::WireHealth {
                state: gate::WireState::Ready,
                detail: "客体已确认".to_owned(),
            },
        };
        assert_eq!(opened.wire_line(), "wire: 就绪 — 客体已确认");
        assert!(
            GateOpened::wire_line(&GateOpened {
                message: String::new(),
                wire: gate::WireHealth {
                    state: gate::WireState::Degraded,
                    detail: "x".to_owned(),
                }
            })
            .starts_with("wire: 退化 — ")
        );
    }

    #[test]
    fn no_caller_reports_success_without_the_guest() {
        // F-144: `gate_open_flow` returning Ok only means the gate is open.
        // Every caller must look at the wire before telling the user the
        // environment works. The serve paths have no guest to test against,
        // so their decision is pinned where it is written.
        let serve = include_str!("serve.rs");
        let vm = include_str!("cmds/vm.rs");
        assert_eq!(
            serve.matches("crate::gateopen::gate_open_flow(").count(),
            2,
            "serve has exactly two callers and both are pinned below"
        );
        // The exit check: a stage of its own, and a failure without the guest.
        assert!(serve.contains("if opened.wire.state == creance_gate::gate::WireState::Ready {"));
        assert!(serve.contains("\"guest-route\","));
        // Node verification with a running environment.
        assert!(serve.contains("if opened.wire.state != creance_gate::gate::WireState::Ready {"));
        // The CLI: the wire line is printed, and the exit follows the guest.
        assert_eq!(vm.matches("crate::gateopen::gate_open_flow(").count(), 1);
        assert!(vm.contains("i32::from(opened.wire.state != gate::WireState::Ready)"));
        assert!(vm.contains("println!(\"{}\", opened.wire_line());"));
        // The flow itself asks the gate that was just opened, through the
        // bounded wait (pinned on the production half of this file, so the
        // pin cannot be satisfied by the tests above).
        let flow = include_str!("gateopen.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        assert!(flow.contains("let wire = wait_for_wire("));
        assert!(flow.contains("gate::GateClient::open(&instance_dir)"));
        assert!(flow.contains(".and_then(|c| c.status())"));
    }

    #[test]
    fn wait_for_returns_the_first_answer_and_gives_up_on_a_budget() {
        assert_eq!(wait_for(|| Some(7), std::time::Duration::ZERO), Some(7));
        // Polled again and again until the answer comes.
        let mut polls = 0;
        let found = wait_for(
            || {
                polls += 1;
                (polls >= 3).then_some(polls)
            },
            std::time::Duration::from_secs(5),
        );
        assert_eq!(found, Some(3));
        // Nothing comes: the budget ends it, and the budget is honoured.
        let started = std::time::Instant::now();
        assert_eq!(
            wait_for(|| None::<u8>, std::time::Duration::from_millis(200)),
            None
        );
        assert!(
            started.elapsed() >= std::time::Duration::from_millis(200)
                && started.elapsed() < std::time::Duration::from_secs(5),
            "waited {:?}",
            started.elapsed()
        );
    }

    #[test]
    fn the_flow_waits_for_the_daemons_record_before_reading_it() {
        // A freshly spawned daemon publishes its record a moment after
        // spawn_daemon returns; reading it before that was a bare ENOENT.
        let flow = include_str!("gateopen.rs")
            .split("#[cfg(test)]")
            .next()
            .unwrap();
        let spawned = flow.find("gate::spawn_daemon(").unwrap();
        let waited = flow
            .find("if !wait_for_gate_record(&instance_dir) {")
            .expect("the flow must wait for the record");
        let opened = flow.rfind("let s = gate::open(").unwrap();
        assert!(
            spawned < waited && waited < opened,
            "spawn, then wait for the record, then open"
        );
    }
}
