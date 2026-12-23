//! The shield's verdict — decided here, from facts the backend really has,
//! never in the interface (design spec §5).
//!
//! Red when the agent's core work, working online, is blocked: the
//! environment is stopped or incomplete, the network is not connected, the
//! exit is off. Amber when the core work is not blocked but there is
//! something the user should know. Green only when every fact is there and
//! says so: a fact the backend does not have reads as unknown, never as
//! fine. When in doubt, red — calling something serious light costs the
//! user more than the other way round.
//!
//! F-147: the workbench showed 「环境已就绪」 for an environment whose first
//! boot had not installed the egress core. `creance up` had recorded what
//! was missing and nothing read it. That record is one of the facts here,
//! and the status endpoint carries the verdict next to `environment_ready`
//! (which says only that onboarding ended).

use crate::api::{
    self, ApiGateState, ApiWireState, ReadinessAction, ReadinessActionId, ReadinessRow,
    ReadinessRowId, ReadinessState, StatusResponse,
};
use creance_vm::toolchain::Missing;
use std::time::{Duration, SystemTime};

/// How long before the network authorization runs out the user is told.
pub const EXPIRING_SOON: Duration = Duration::from_secs(5 * 60);
/// A security check older than this is a reminder.
pub const SECURITY_CHECK_MAX_AGE: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// What the verdict is made of. Every field is something the backend
/// really has; `None` means it does not have it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Facts {
    pub configured: bool,
    pub setup_completed: bool,
    /// The onboarding marker: the first `up` ran to its end. Not a
    /// statement that the environment is usable.
    pub environment_ready: bool,
    pub transition: Option<Transition>,
    pub vm: api::VmState,
    pub config_drift: Option<bool>,
    /// What the guest said it is missing. `None`: never asked, or it gave
    /// no answer.
    pub toolchain: Option<Missing>,
    pub store: api::StoreState,
    pub core: api::CoreState,
    /// `None` when no gate daemon is serving.
    pub gate: Option<Gate>,
    /// When the last security check ran and whether it passed.
    pub security_check: Option<SecurityCheck>,
    pub now: SystemTime,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Transition {
    Creating,
    Starting,
}

impl Transition {
    fn label(self) -> &'static str {
        match self {
            Self::Creating => "正在创建",
            Self::Starting => "正在启动",
        }
    }
}

/// What the gate daemon reports. `serving` is false when there is no
/// daemon; the rest is its own word then and is not used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Gate {
    pub state: ApiGateState,
    /// An authorization was opened at some point: a closed gate then means
    /// the network went down, not that it was never connected.
    pub ever_opened: bool,
    pub lease_remaining: Option<Duration>,
    pub wire: ApiWireState,
    pub wire_detail: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SecurityCheck {
    pub ran_at: SystemTime,
    pub passed: bool,
}

impl Facts {
    /// The facts as the status endpoint already reports them, plus the
    /// toolchain record it does not carry.
    pub fn from_status(
        status: &StatusResponse,
        toolchain: Option<Missing>,
        now: SystemTime,
    ) -> Self {
        let gate = (status.gate.epoch.is_some() || status.gate.state == ApiGateState::Unknown)
            .then(|| Gate {
                state: status.gate.state,
                ever_opened: status.gate.opened_at != 0,
                lease_remaining: (status.gate.state == ApiGateState::Open)
                    .then_some(Duration::from_secs(status.gate.lease_remaining_s)),
                wire: status.gate.wire.state,
                wire_detail: status.gate.wire.detail.clone(),
            });
        Self {
            configured: status.configured,
            setup_completed: status.setup_completed,
            environment_ready: status.environment_ready,
            transition: if status.setup_in_flight {
                Some(Transition::Creating)
            } else {
                status.up_in_flight.then_some(Transition::Starting)
            },
            vm: status.vm_state,
            config_drift: status.config_drift,
            toolchain,
            store: status.store_state,
            core: status.core_state,
            gate,
            security_check: status.security.as_ref().map(|report| SecurityCheck {
                ran_at: unix(report.ran_at),
                passed: report.passed,
            }),
            now,
        }
    }
}

fn unix(seconds: u64) -> SystemTime {
    SystemTime::UNIX_EPOCH + Duration::from_secs(seconds)
}

/// The verdict.
pub fn judge(f: &Facts) -> api::ReadinessResponse {
    let mut reminders = Reminders::default();
    let environment = environment_row(f, &mut reminders);
    let network = network_row(f, &mut reminders);
    let security = security_row(f, &mut reminders);
    let lines = [
        (ReadinessRowId::Environment, &environment),
        (ReadinessRowId::Network, &network),
        (ReadinessRowId::SecurityCheck, &security),
    ];
    // The worst line decides; a reminder makes it amber even when every
    // line is green.
    let worst = lines
        .iter()
        .map(|(_, line)| line.state)
        .max()
        .expect("three lines")
        .max(if reminders.is_empty() {
            ReadinessState::Ok
        } else {
            ReadinessState::Attention
        });
    // The line that decided the shield, in panel order. There is none when
    // only reminders made it amber.
    let said = lines
        .iter()
        .find(|(_, line)| line.state == worst)
        .map(|(_, line)| line);

    let (shield, label, reason, action) = match worst {
        ReadinessState::Down => {
            let said = said.expect("a red line");
            (
                worst,
                said.fault.clone(),
                said.fault_reason.clone(),
                said.action.clone(),
            )
        }
        ReadinessState::Attention => {
            let first = reminders.first().expect("amber means a reminder");
            (
                worst,
                format!("可用，{} 项提醒", reminders.len()),
                first.0.clone(),
                first.1.clone(),
            )
        }
        ReadinessState::Unknown => {
            let said = said.expect("an unknown line");
            (
                worst,
                said.unknown.clone(),
                said.evidence.clone(),
                said.action.clone(),
            )
        }
        ReadinessState::Ok => (
            worst,
            "已就绪".to_owned(),
            [
                environment.evidence.as_str(),
                network.evidence.as_str(),
                security.evidence.as_str(),
            ]
            .join("；"),
            None,
        ),
    };
    api::ReadinessResponse {
        shield,
        label,
        reason,
        action,
        reminders: reminders.0.iter().map(|(text, _)| text.clone()).collect(),
        rows: lines
            .into_iter()
            .map(|(id, line)| ReadinessRow {
                id,
                state: line.state,
                evidence: line.evidence.clone(),
                action: line.action.clone(),
            })
            .collect(),
    }
}

/// One line of the panel, before it becomes wire data.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Line {
    state: ReadinessState,
    evidence: String,
    action: Option<ReadinessAction>,
    /// The shield's words when this line is the red one.
    fault: String,
    /// The banner's sentence then.
    fault_reason: String,
    /// The shield's words when this line is the unknown one.
    unknown: String,
}

impl Line {
    fn unconfirmed(label: &str, evidence: &str) -> Self {
        let mut line = Self::new(ReadinessState::Unknown, evidence);
        line.unknown = label.into();
        line.with(act(ReadinessActionId::RefreshStatus, "重新检查"))
    }

    fn new(state: ReadinessState, evidence: &str) -> Self {
        Self {
            state,
            evidence: evidence.to_owned(),
            action: None,
            fault: String::new(),
            fault_reason: String::new(),
            unknown: evidence.to_owned(),
        }
    }
    fn with(mut self, action: Option<ReadinessAction>) -> Self {
        self.action = action;
        self
    }
    /// A red line: what the shield says, and the sentence beside it.
    fn fault(mut self, label: &str, reason: impl Into<String>) -> Self {
        self.fault = label.to_owned();
        self.fault_reason = reason.into();
        self
    }
}

#[derive(Default)]
struct Reminders(Vec<(String, Option<ReadinessAction>)>);

impl Reminders {
    fn note(&mut self, text: String, action: Option<ReadinessAction>) {
        self.0.push((text, action));
    }
    fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
    fn len(&self) -> usize {
        self.0.len()
    }
    fn first(&self) -> Option<&(String, Option<ReadinessAction>)> {
        self.0.first()
    }
}

fn act(id: ReadinessActionId, label: &str) -> Option<ReadinessAction> {
    Some(ReadinessAction {
        id,
        label: label.to_owned(),
    })
}

fn environment_row(f: &Facts, reminders: &mut Reminders) -> Line {
    if let Some(transition) = f.transition {
        return Line::new(ReadinessState::Unknown, transition.label());
    }
    if f.vm == api::VmState::Missing && !f.configured {
        return Line::new(ReadinessState::Unknown, "尚未设置")
            .with(act(ReadinessActionId::StartSetup, "开始设置"));
    }
    match f.vm {
        api::VmState::Unknown => {
            Line::unconfirmed("环境状态未知", "暂时无法确认环境是否在运行，请重新检查。")
        }
        api::VmState::Missing => {
            if f.setup_completed {
                Line::unconfirmed(
                    "环境需要核对",
                    "找不到已创建的环境，请核对环境目录和磁盘后重新检查。",
                )
            } else {
                Line::new(ReadinessState::Unknown, "尚未创建环境")
                    .with(act(ReadinessActionId::CreateEnvironment, "创建环境"))
            }
        }
        api::VmState::Stopped => Line::new(ReadinessState::Down, "已停止")
            .fault("环境已停止", "环境没有在运行。终端和文件都不可用。")
            .with(act(ReadinessActionId::StartEnvironment, "启动环境")),
        api::VmState::Running => {
            if f.config_drift == Some(true) {
                return Line::new(ReadinessState::Down, "创建之后配置改过")
                    .fault(
                        "环境配置已变更",
                        "创建环境之后改过时区或语言。请恢复原配置并重新检查。",
                    )
                    .with(act(ReadinessActionId::RefreshStatus, "重新检查"));
            }
            if !f.environment_ready {
                return Line::new(ReadinessState::Down, "上一次启动没有走完")
                    .fault(
                        "环境没有创建完成",
                        "上一次启动没有走完，环境还不能用。重新启动会接着做。",
                    )
                    .with(act(ReadinessActionId::RefreshStatus, "重新检查"));
            }
            if f.config_drift.is_none() {
                return Line::unconfirmed("配置待核对", "运行中 · 没能核对配置，请重新检查。");
            }
            let Some(missing) = &f.toolchain else {
                return Line::unconfirmed(
                    "工具状态未知",
                    "运行中 · 暂时无法确认工具是否齐全。下次启动环境时会再次核对。",
                );
            };
            if !missing.required.is_empty() {
                let what = parts(&missing.required);
                return Line::new(ReadinessState::Down, &format!("运行中 · 缺少{what}"))
                    .fault(
                        "环境不完整",
                        format!(
                            "首次安装缺少{what}。请先备份磁盘和工作区，再在独立的新环境中安装。"
                        ),
                    )
                    .with(act(ReadinessActionId::RefreshStatus, "重新检查"));
            }
            if !missing.agents.is_empty() {
                reminders.note(
                    format!(
                        "还没有安装 {}；可以在 Agent 面板里联网安装。",
                        agents(&missing.agents)
                    ),
                    act(ReadinessActionId::OpenAgents, "打开 Agent 面板"),
                );
                return Line::new(
                    ReadinessState::Attention,
                    &format!("运行中 · 还没有安装 {}", agents(&missing.agents)),
                );
            }
            Line::new(ReadinessState::Ok, "运行中 · 完整")
        }
    }
}

fn network_row(f: &Facts, reminders: &mut Reminders) -> Line {
    if let Some(transition) = f.transition {
        return Line::new(ReadinessState::Unknown, transition.label());
    }
    if f.store == api::StoreState::Unknown {
        return Line::unconfirmed("节点库状态未知", "暂时无法读取节点库，请检查文件后重试。");
    }
    if f.vm == api::VmState::Unknown {
        return Line::new(ReadinessState::Unknown, "环境运行状态待确认");
    }
    if f.vm != api::VmState::Running {
        return Line::new(ReadinessState::Unknown, "环境没有在运行");
    }
    if f.core == api::CoreState::Unknown {
        return Line::unconfirmed(
            "代理核心状态未知",
            "暂时无法确认代理核心与当前节点配置一致，请核对节点后重新检查。",
        );
    }
    let Some(gate) = &f.gate else {
        return Line::new(ReadinessState::Down, "未连接")
            .fault("网络未连接", "环境在运行，但还没有连上网络。")
            .with(act(ReadinessActionId::Connect, "连接网络"));
    };
    match gate.state {
        ApiGateState::Unknown => Line::unconfirmed(
            "闸门状态未知",
            "无法核实所选环境的闸门和通路，请核对配置后重新检查。",
        ),
        ApiGateState::Closed => {
            if gate.ever_opened {
                Line::new(ReadinessState::Down, "已断开")
                    .fault(
                        "网络已断开",
                        "环境在运行，但网络已断开（授权到期，或者被关掉了）。终端和文件仍可用。",
                    )
                    .with(act(ReadinessActionId::Reconnect, "重新联网"))
            } else {
                Line::new(ReadinessState::Down, "未连接")
                    .fault("网络未连接", "环境在运行，但还没有连上网络。")
                    .with(act(ReadinessActionId::Connect, "连接网络"))
            }
        }
        ApiGateState::Checking => Line::new(ReadinessState::Unknown, "正在连接"),
        ApiGateState::Open => match gate.wire {
            ApiWireState::Syncing => Line::new(ReadinessState::Unknown, "正在连接"),
            ApiWireState::Ready => {
                let left = gate.lease_remaining.map(|left| {
                    format!(
                        " · 授权还剩{}",
                        if left.as_secs() >= 60 {
                            format!(" {} 分钟", left.as_secs() / 60)
                        } else {
                            "不到 1 分钟".to_owned()
                        }
                    )
                });
                if let Some(left) = gate.lease_remaining
                    && left <= EXPIRING_SOON
                {
                    let minutes = (left.as_secs() / 60).max(1);
                    reminders.note(
                        format!("网络授权大约 {minutes} 分钟后到期；到期后环境里的网络会断开。"),
                        act(ReadinessActionId::Reauthorize, "重新授权"),
                    );
                }
                Line::new(
                    ReadinessState::Ok,
                    &format!("已连接{}", left.unwrap_or_default()),
                )
            }
            ApiWireState::Degraded => Line::new(ReadinessState::Down, "连接不上")
                .fault(
                    "网络异常",
                    format!("网络不通：{}。终端和文件仍可用。", gate.wire_detail),
                )
                .with(act(ReadinessActionId::Reconnect, "重新联网")),
            // `Off` under an open gate is the daemon contradicting itself;
            // it is not evidence of anything better than `Unknown`.
            ApiWireState::Unknown | ApiWireState::Off => {
                Line::new(ReadinessState::Down, "连接不上")
                    .fault(
                        "网络异常",
                        "闸门开着，但环境没有确认自己的网络。终端和文件仍可用。",
                    )
                    .with(act(ReadinessActionId::Reconnect, "重新联网"))
            }
        },
    }
}

fn security_row(f: &Facts, reminders: &mut Reminders) -> Line {
    // Nothing to check until there is an environment to check.
    if f.transition.is_some() || f.vm != api::VmState::Running {
        return Line::new(ReadinessState::Unknown, "环境运行之后再检查");
    }
    let Some(check) = f.security_check else {
        reminders.note(
            "还没有运行过安全检查。".to_owned(),
            act(ReadinessActionId::RunSecurityCheck, "运行安全检查"),
        );
        return Line::new(ReadinessState::Attention, "还没有运行过");
    };
    let age = f.now.duration_since(check.ran_at).unwrap_or_default();
    if !check.passed {
        return Line::new(ReadinessState::Down, &format!("{} · 没有通过", ago(age)))
            .fault(
                "安全检查没有通过",
                format!("{}运行的安全检查没有通过，环境可能拦不住 agent。", ago(age)),
            )
            .with(act(ReadinessActionId::RunSecurityCheck, "重新检查"));
    }
    if age > SECURITY_CHECK_MAX_AGE {
        reminders.note(
            format!("安全检查已经 {} 天没有运行。", age.as_secs() / 86_400),
            act(ReadinessActionId::RunSecurityCheck, "重新检查"),
        );
        return Line::new(
            ReadinessState::Attention,
            &format!("{} · 上次全部通过", ago(age)),
        );
    }
    Line::new(ReadinessState::Ok, &format!("{} · 全部通过", ago(age)))
        .with(act(ReadinessActionId::RunSecurityCheck, "重新检查"))
}

/// How long ago, in the words the status bar uses.
fn ago(age: Duration) -> String {
    let seconds = age.as_secs();
    if seconds < 60 {
        "刚刚".to_owned()
    } else if seconds < 3_600 {
        format!("{} 分钟前", seconds / 60)
    } else if seconds < 86_400 {
        format!("{} 小时前", seconds / 3_600)
    } else {
        format!("{} 天前", seconds / 86_400)
    }
}

/// The product's own parts, in the user's words.
fn parts(names: &[String]) -> String {
    names
        .iter()
        .map(|name| match name.as_str() {
            "node" => "Node.js",
            "creance-egress" => "出口核心",
            "creance-browser" => "浏览器",
            "creance-browser runtime libraries" => "浏览器的运行库",
            "Xvnc" | "openbox" => "桌面",
            other => other,
        })
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .collect::<Vec<_>>()
        .join("、")
}

fn agents(ids: &[String]) -> String {
    ids.iter()
        .map(|id| {
            // Guest audit rows contain command names, while the panel uses IDs.
            crate::agents::REGISTRY
                .iter()
                .find(|agent| agent.kind == "cli" && (agent.launch == id || agent.id == id))
                .map(|agent| agent.name)
                .unwrap_or(id.as_str())
                .to_owned()
        })
        .collect::<Vec<_>>()
        .join("、")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A fixed clock: the verdict must not depend on when the test runs.
    fn now() -> SystemTime {
        unix(1_800_000_000)
    }

    fn ready() -> Facts {
        Facts {
            configured: true,
            setup_completed: true,
            environment_ready: true,
            transition: None,
            vm: api::VmState::Running,
            config_drift: Some(false),
            toolchain: Some(Missing::default()),
            store: api::StoreState::Loaded,
            core: api::CoreState::Running,
            gate: Some(Gate {
                state: ApiGateState::Open,
                ever_opened: true,
                lease_remaining: Some(Duration::from_secs(12 * 60)),
                wire: ApiWireState::Ready,
                wire_detail: String::new(),
            }),
            security_check: Some(SecurityCheck {
                ran_at: now() - Duration::from_secs(3 * 60),
                passed: true,
            }),
            now: now(),
        }
    }

    fn missing(required: &[&str], agents: &[&str]) -> Missing {
        Missing {
            required: required.iter().map(|s| s.to_string()).collect(),
            agents: agents.iter().map(|s| s.to_string()).collect(),
        }
    }

    fn with(f: &Facts, change: impl FnOnce(&mut Facts)) -> Facts {
        let mut f = f.clone();
        change(&mut f);
        f
    }

    fn shield(f: &Facts) -> ReadinessState {
        judge(f).shield
    }

    #[test]
    fn everything_there_and_fine_is_ready() {
        let verdict = judge(&ready());
        assert_eq!(verdict.shield, ReadinessState::Ok);
        assert_eq!(verdict.label, "已就绪");
        assert!(verdict.action.is_none());
        assert!(verdict.reminders.is_empty());
        assert_eq!(
            verdict.reason,
            "运行中 · 完整；已连接 · 授权还剩 12 分钟；3 分钟前 · 全部通过"
        );
        assert_eq!(
            verdict.rows.iter().map(|row| row.state).collect::<Vec<_>>(),
            [ReadinessState::Ok; 3]
        );
    }

    #[test]
    fn a_missing_egress_core_is_red_not_ready() {
        // F-147 as it happened: the first boot did not install the egress
        // core, `creance up` recorded it, the workbench said ready.
        let verdict = judge(&with(&ready(), |f| {
            f.toolchain = Some(missing(&["creance-egress"], &[]));
        }));
        assert_eq!(verdict.shield, ReadinessState::Down);
        assert_eq!(verdict.label, "环境不完整");
        assert!(
            verdict.reason.contains("缺少出口核心"),
            "{}",
            verdict.reason
        );
        assert_eq!(
            verdict.action.map(|a| a.id),
            Some(ReadinessActionId::RefreshStatus)
        );
        assert_eq!(
            verdict.rows[0].evidence, "运行中 · 缺少出口核心",
            "the product's part is named in the user's words"
        );
    }

    #[test]
    fn a_missing_agent_cli_is_a_reminder() {
        let verdict = judge(&with(&ready(), |f| {
            f.toolchain = Some(creance_vm::toolchain::classify(
                "missing claude\nmissing codex\n",
            ));
        }));
        assert_eq!(verdict.shield, ReadinessState::Attention);
        assert_eq!(verdict.label, "可用，1 项提醒");
        assert!(
            verdict.reason.contains("Claude Code CLI、Codex CLI"),
            "{}",
            verdict.reason
        );
        assert_eq!(
            verdict.action.map(|a| a.id),
            Some(ReadinessActionId::OpenAgents)
        );
        assert_eq!(verdict.reminders.len(), 1);
    }

    #[test]
    fn the_environment_itself_blocks_work() {
        let stopped = with(&ready(), |f| f.vm = api::VmState::Stopped);
        assert_eq!(judge(&stopped).label, "环境已停止");
        assert_eq!(
            judge(&stopped).action.map(|a| a.id),
            Some(ReadinessActionId::StartEnvironment)
        );

        let unfinished = with(&ready(), |f| f.environment_ready = false);
        assert_eq!(judge(&unfinished).label, "环境没有创建完成");

        let drifted = with(&ready(), |f| f.config_drift = Some(true));
        assert_eq!(judge(&drifted).label, "环境配置已变更");

        let gone = with(&ready(), |f| f.vm = api::VmState::Missing);
        assert_eq!(judge(&gone).shield, ReadinessState::Unknown);
        assert_eq!(
            judge(&gone).action.map(|a| a.id),
            Some(ReadinessActionId::RefreshStatus)
        );

        // A desktop that did not install is incomplete too: it cannot be
        // added later, and in doubt red.
        let no_desktop = with(&ready(), |f| {
            f.toolchain = Some(missing(&["Xvnc", "openbox"], &[]));
        });
        assert_eq!(judge(&no_desktop).label, "环境不完整");
        assert_eq!(judge(&no_desktop).rows[0].evidence, "运行中 · 缺少桌面");
    }

    #[test]
    fn the_network_is_red_when_the_agent_cannot_work_online() {
        let never = with(&ready(), |f| f.gate = None);
        assert_eq!(judge(&never).label, "网络未连接");
        assert_eq!(
            judge(&never).action.map(|a| a.id),
            Some(ReadinessActionId::Connect)
        );

        let unverified = with(&ready(), |f| {
            f.gate.as_mut().unwrap().state = ApiGateState::Unknown
        });
        assert_eq!(
            judge(&unverified).action.map(|a| a.id),
            Some(ReadinessActionId::RefreshStatus)
        );
        assert_eq!(judge(&unverified).label, "闸门状态未知");
        let expired = with(&ready(), |f| {
            f.gate = Some(Gate {
                state: ApiGateState::Closed,
                ever_opened: true,
                lease_remaining: None,
                wire: ApiWireState::Off,
                wire_detail: "闸门已关闭，通路断开".to_owned(),
            });
        });
        assert_eq!(judge(&expired).label, "网络已断开");
        assert_eq!(
            judge(&expired).action.map(|a| a.id),
            Some(ReadinessActionId::Reconnect)
        );

        let degraded = with(&ready(), |f| {
            if let Some(gate) = &mut f.gate {
                gate.wire = ApiWireState::Degraded;
                gate.wire_detail = "客体里的出口路由缺失".to_owned();
            }
        });
        assert_eq!(judge(&degraded).label, "网络异常");
        assert!(judge(&degraded).reason.contains("客体里的出口路由缺失"));

        let silent = with(&ready(), |f| {
            if let Some(gate) = &mut f.gate {
                gate.wire = ApiWireState::Unknown;
            }
        });
        assert_eq!(judge(&silent).shield, ReadinessState::Down);
    }

    #[test]
    fn status_observations_do_not_claim_an_outage_or_suggest_restarting_on_a_failed_check() {
        let unchecked = with(&ready(), |f| {
            f.core = api::CoreState::Unknown;
            f.security_check = None;
        });
        let verdict = api::json(&judge(&unchecked));
        assert_eq!(verdict["shield"], "unknown");
        assert_eq!(verdict["action"]["id"], "refresh_status");
        assert!(!verdict.to_string().contains("没有在运行"));
        assert!(!verdict.to_string().contains("已断开"));
    }

    #[test]
    fn status_observations_never_offer_to_start_an_already_running_vm_to_check_tools() {
        let unchecked = with(&ready(), |f| f.toolchain = None);
        let verdict = api::json(&judge(&unchecked));
        assert_eq!(verdict["shield"], "unknown");
        assert_eq!(verdict["action"]["id"], "refresh_status");
        assert!(!verdict.to_string().contains("start_environment"));
    }

    #[test]
    fn on_its_way_is_not_ready_and_not_red() {
        let checking = with(&ready(), |f| {
            f.gate = Some(Gate {
                state: ApiGateState::Checking,
                ever_opened: false,
                lease_remaining: None,
                wire: ApiWireState::Off,
                wire_detail: String::new(),
            });
        });
        assert_eq!(judge(&checking).shield, ReadinessState::Unknown);
        assert_eq!(judge(&checking).label, "正在连接");

        let syncing = with(&ready(), |f| {
            if let Some(gate) = &mut f.gate {
                gate.wire = ApiWireState::Syncing;
            }
        });
        assert_eq!(judge(&syncing).shield, ReadinessState::Unknown);

        let creating = with(&ready(), |f| f.transition = Some(Transition::Creating));
        assert_eq!(judge(&creating).shield, ReadinessState::Unknown);
        assert_eq!(judge(&creating).label, "正在创建");
    }

    #[test]
    fn nothing_set_up_is_grey_with_the_way_forward() {
        let fresh = Facts {
            configured: false,
            setup_completed: false,
            environment_ready: false,
            transition: None,
            vm: api::VmState::Missing,
            config_drift: None,
            toolchain: None,
            store: api::StoreState::Empty,
            core: api::CoreState::Unknown,
            gate: None,
            security_check: None,
            now: now(),
        };
        let verdict = judge(&fresh);
        assert_eq!(verdict.shield, ReadinessState::Unknown);
        assert_eq!(verdict.label, "尚未设置");
        assert_eq!(
            verdict.action.map(|a| a.id),
            Some(ReadinessActionId::StartSetup)
        );

        let uncreated = with(&fresh, |f| f.configured = true);
        assert_eq!(judge(&uncreated).label, "尚未创建环境");
        assert_eq!(
            judge(&uncreated).action.map(|a| a.id),
            Some(ReadinessActionId::CreateEnvironment)
        );
    }

    #[test]
    fn a_fact_the_backend_does_not_have_is_never_green() {
        // Each one dropped from an otherwise ready set of facts.
        let dropped: [(&str, Facts); 4] = [
            (
                "toolchain never asked",
                with(&ready(), |f| f.toolchain = None),
            ),
            ("no gate daemon", with(&ready(), |f| f.gate = None)),
            (
                "no security check on record",
                with(&ready(), |f| f.security_check = None),
            ),
            (
                "drift never compared",
                with(&ready(), |f| f.config_drift = None),
            ),
        ];
        for (what, facts) in dropped {
            let verdict = judge(&facts);
            assert_ne!(verdict.shield, ReadinessState::Ok, "{what}");
            assert_ne!(verdict.label, "已就绪", "{what}");
        }
        // An absent record must not prompt a start of a running machine.
        let unasked = judge(&with(&ready(), |f| f.toolchain = None));
        assert_eq!(unasked.shield, ReadinessState::Unknown);
        assert_eq!(
            unasked.action.map(|a| a.id),
            Some(ReadinessActionId::RefreshStatus)
        );
    }

    #[test]
    fn the_security_check_is_a_reminder_when_old_and_red_when_it_failed() {
        let stale = with(&ready(), |f| {
            f.security_check = Some(SecurityCheck {
                ran_at: now() - Duration::from_secs(9 * 86_400),
                passed: true,
            });
        });
        let verdict = judge(&stale);
        assert_eq!(verdict.shield, ReadinessState::Attention);
        assert!(verdict.reason.contains("9 天"), "{}", verdict.reason);
        assert_eq!(verdict.rows[2].evidence, "9 天前 · 上次全部通过");

        let failed = with(&ready(), |f| {
            if let Some(check) = &mut f.security_check {
                check.passed = false;
            }
        });
        let verdict = judge(&failed);
        assert_eq!(verdict.shield, ReadinessState::Down);
        assert_eq!(verdict.label, "安全检查没有通过");
        assert_eq!(
            verdict.action.map(|a| a.id),
            Some(ReadinessActionId::RunSecurityCheck)
        );

        // A check dated in the future (a clock that moved) reads as just
        // run: it is not treated as older than it can be known to be.
        let ahead = with(&ready(), |f| {
            f.security_check = Some(SecurityCheck {
                ran_at: now() + Duration::from_secs(86_400),
                passed: true,
            });
        });
        assert_eq!(shield(&ahead), ReadinessState::Ok);
        assert_eq!(judge(&ahead).rows[2].evidence, "刚刚 · 全部通过");
    }

    #[test]
    fn an_authorization_about_to_run_out_is_announced() {
        let soon = with(&ready(), |f| {
            if let Some(gate) = &mut f.gate {
                gate.lease_remaining = Some(Duration::from_secs(4 * 60 + 30));
            }
        });
        let verdict = judge(&soon);
        assert_eq!(verdict.shield, ReadinessState::Attention);
        assert_eq!(verdict.label, "可用，1 项提醒");
        assert!(
            verdict.reason.contains("4 分钟后到期"),
            "{}",
            verdict.reason
        );
        assert_eq!(
            verdict.action.map(|a| a.id),
            Some(ReadinessActionId::Reauthorize)
        );

        let barely = with(&ready(), |f| {
            if let Some(gate) = &mut f.gate {
                gate.lease_remaining = Some(Duration::from_secs(40));
            }
        });
        assert!(
            judge(&barely).reason.contains("1 分钟后到期"),
            "{}",
            judge(&barely).reason
        );

        let comfortable = with(&ready(), |f| {
            if let Some(gate) = &mut f.gate {
                gate.lease_remaining = Some(Duration::from_secs(6 * 60));
            }
        });
        assert_eq!(shield(&comfortable), ReadinessState::Ok);
    }

    #[test]
    fn reminders_are_counted_and_the_worst_leads() {
        let verdict = judge(&with(&ready(), |f| {
            f.toolchain = Some(missing(&[], &["claude-code"]));
            f.security_check = None;
        }));
        assert_eq!(verdict.label, "可用，2 项提醒");
        assert_eq!(verdict.reminders.len(), 2);
        assert!(verdict.reminders[0].contains("Claude Code"));
        assert!(verdict.reminders[1].contains("安全检查"));

        // Red outranks amber: one red line and the shield is red, with
        // that line's own words and action.
        let verdict = judge(&with(&ready(), |f| {
            f.toolchain = Some(missing(&[], &["claude-code"]));
            f.vm = api::VmState::Stopped;
        }));
        assert_eq!(verdict.shield, ReadinessState::Down);
        assert_eq!(verdict.label, "环境已停止");
        assert_eq!(
            verdict.action.map(|a| a.id),
            Some(ReadinessActionId::StartEnvironment)
        );
    }

    #[test]
    fn the_facts_come_from_what_the_status_already_reports() {
        // No daemon: the status says so with a closed gate and no epoch.
        let status = StatusResponse {
            instance: String::new(),
            configured: true,
            setup_completed: true,
            environment_ready: true,
            onboarding_complete: true,
            first_run: api::FirstRunView::for_profile(false, true),
            up_in_flight: false,
            setup_in_flight: true,
            config_error: None,
            store_state: api::StoreState::Empty,
            sources: 0,
            nodes: 0,
            selected: String::new(),
            core_state: api::CoreState::Unknown,
            core_running: false,
            applied: false,
            vm_running: false,
            vm_state: api::VmState::Running,
            config_drift: Some(false),
            environment: api::EnvironmentResponse {
                name: None,
                hostname: None,
                specs: None,
            },
            exit_drift: None,
            readiness: api::ReadinessResponse::unknown("", ""),
            gate: api::GateStatusResponse {
                state: ApiGateState::Closed,
                reason: "gate daemon not running".to_owned(),
                epoch: None,
                opened_at: 0,
                lease_remaining_s: 0,
                open_for_s: None,
                max_open_s: None,
                counts: None,
                wire: api::WireHealthResponse {
                    state: ApiWireState::Off,
                    detail: "gate daemon not running".to_owned(),
                },
            },
            timezone: None,
            locale: None,
            route: None,
            exit: None,
            exit_bind: None,
            security: None,
            runtime: None,
        };
        let facts = Facts::from_status(&status, Some(missing(&["creance-egress"], &[])), now());
        assert!(facts.gate.is_none(), "no epoch means no daemon");
        assert_eq!(facts.transition, Some(Transition::Creating));
        assert_eq!(facts.vm, api::VmState::Running);
        assert_eq!(
            facts.security_check, None,
            "no report on record is no report, not a pass"
        );

        // A serving daemon with an open gate and four minutes left.
        let status = api::StatusResponse {
            store_state: api::StoreState::Loaded,
            core_state: api::CoreState::Running,
            core_running: true,
            up_in_flight: false,
            setup_in_flight: false,
            gate: api::GateStatusResponse {
                state: ApiGateState::Open,
                epoch: Some(3),
                opened_at: 1_800_000_000 - 60,
                lease_remaining_s: 4 * 60,
                wire: api::WireHealthResponse {
                    state: ApiWireState::Ready,
                    detail: String::new(),
                },
                ..status.gate.clone()
            },
            security: Some(api::SecurityCheckBrief {
                passed: true,
                total: 1,
                contained: 1,
                escaped: 0,
                not_enforced: 0,
                ran_at: 1_800_000_000 - 120,
                items: Vec::new(),
            }),
            ..status
        };
        let facts = Facts::from_status(&status, Some(Missing::default()), now());
        let gate = facts.gate.clone().expect("a daemon");
        assert!(gate.ever_opened);
        assert_eq!(gate.lease_remaining, Some(Duration::from_secs(4 * 60)));
        assert_eq!(facts.security_check.map(|check| check.passed), Some(true));
        let verdict = judge(&facts);
        assert_eq!(verdict.shield, ReadinessState::Attention);
        assert_eq!(
            verdict.action.map(|a| a.id),
            Some(ReadinessActionId::Reauthorize)
        );
    }

    #[test]
    fn the_verdict_is_green_only_through_the_judgement() {
        // The wire type has no way to come out green by being left empty.
        let blank = api::ReadinessResponse::unknown("", "");
        assert_eq!(blank.shield, ReadinessState::Unknown);
        assert!(
            !blank
                .action
                .is_some_and(|action| action.id == ReadinessActionId::RebuildEnvironment)
        );
        let json = serde_json::to_value(judge(&ready())).unwrap();
        assert_eq!(json["shield"], "ok");
        assert_eq!(json["rows"][1]["id"], "network");
        assert!(json.get("action").is_none(), "ready has nothing to do");
    }
}
