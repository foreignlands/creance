//! Typed serve API contracts. The JSON field names here are the wire format;
//! `types.gen.ts` is generated from these structures and must never be edited
//! by hand.

use crate::lifecycle::{Category, OperationFailure, Stage};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use ts_rs::TS;

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct OperationError {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub run_id: Option<u64>,
    pub error: String,
    pub failure: OperationFailure,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ErrorResponse {
    pub error: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct OkResponse {
    pub ok: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ConfigResetResponse {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub backup: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct InitResponse {
    pub ok: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub already_exists: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct SetupRequest {
    pub memory: u32,
    pub cpus: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct SetupProgressResponse {
    pub phase: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct AcceptedResponse {
    pub accepted: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub already_running: Option<bool>,
    pub run_id: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "kebab-case")]
pub enum OperationAction {
    Setup,
    Up,
    Stop,
    SecurityCheck,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum OperationState {
    Running,
    Succeeded,
    Failed,
    Unknown,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct OperationSummary {
    pub action: OperationAction,
    pub run_id: u64,
    pub state: OperationState,
    pub started_at: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub finished_at: Option<u64>,
    pub phase: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub failure: Option<OperationFailure>,
    pub next_step: String,
    pub retryable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct RecentOperations {
    pub operations: Vec<OperationSummary>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct StopResponse {
    pub ok: bool,
    pub run_id: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct Event {
    pub at: u64,
    pub action: String,
    pub ok: bool,
    #[ts(type = "unknown")]
    pub error: serde_json::Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub failure: Option<OperationFailure>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub run_id: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct EventsResponse {
    pub events: Vec<Event>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum ApiGateState {
    Unknown,
    Closed,
    Checking,
    Open,
}

impl From<creance_gate::gate::GateState> for ApiGateState {
    fn from(value: creance_gate::gate::GateState) -> Self {
        match value {
            creance_gate::gate::GateState::Closed => Self::Closed,
            creance_gate::gate::GateState::Checking => Self::Checking,
            creance_gate::gate::GateState::Open => Self::Open,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, TS, Copy, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub enum ApiWireState {
    Off,
    Syncing,
    Ready,
    Degraded,
    Unknown,
}

impl From<creance_gate::gate::WireState> for ApiWireState {
    fn from(value: creance_gate::gate::WireState) -> Self {
        match value {
            creance_gate::gate::WireState::Off => Self::Off,
            creance_gate::gate::WireState::Syncing => Self::Syncing,
            creance_gate::gate::WireState::Ready => Self::Ready,
            creance_gate::gate::WireState::Degraded => Self::Degraded,
            creance_gate::gate::WireState::Unknown => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct WireHealthResponse {
    pub state: ApiWireState,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

impl From<creance_gate::gate::WireHealth> for WireHealthResponse {
    fn from(value: creance_gate::gate::WireHealth) -> Self {
        Self {
            state: value.state.into(),
            detail: value.detail,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct GateStatusResponse {
    pub state: ApiGateState,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub epoch: Option<u64>,
    pub opened_at: u64,
    pub lease_remaining_s: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub open_for_s: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub max_open_s: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub counts: Option<BTreeMap<String, u64>>,
    pub wire: WireHealthResponse,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ExitEvidenceResponse {
    pub ip: String,
    pub country: String,
    pub observed_at: u64,
    pub corroborated: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ExitPolicyStatus {
    pub mode: String,
    pub scope: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub ip: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub country_code: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS, Copy, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum VmState {
    Missing,
    Stopped,
    Running,
    Unknown,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum StoreState {
    Empty,
    Loaded,
    #[default]
    Unknown,
}

/// A failed configuration check is not evidence that a process exited.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum CoreState {
    Running,
    #[default]
    Unknown,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum SecurityOutcome {
    Contained,
    Escaped,
    NotEnforced,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct SecurityCheckItem {
    pub id: String,
    pub layer: String,
    pub outcome: SecurityOutcome,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct SecurityCheckReport {
    pub passed: bool,
    pub total: usize,
    pub contained: usize,
    pub escaped: usize,
    pub not_enforced: usize,
    pub ran_at: u64,
    pub items: Vec<SecurityCheckItem>,
}

/// One probe as the status tells it: no text. Ids and layers are the probes'
/// own names — the guest's answers with an id that is not a known probe's
/// never reach the report.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SecurityCheckBriefItem {
    pub id: String,
    pub layer: String,
    pub outcome: SecurityOutcome,
}

/// What the status says about the last security check: the report without
/// its text. A detail can name the profile's path, environment variable
/// names and the first characters of what looked like a secret (F-183), so
/// the report itself is asked for with a token; the status is not.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SecurityCheckBrief {
    pub passed: bool,
    pub total: usize,
    pub contained: usize,
    pub escaped: usize,
    pub not_enforced: usize,
    pub ran_at: u64,
    pub items: Vec<SecurityCheckBriefItem>,
}

impl From<&SecurityCheckReport> for SecurityCheckBrief {
    fn from(report: &SecurityCheckReport) -> Self {
        Self {
            passed: report.passed,
            total: report.total,
            contained: report.contained,
            escaped: report.escaped,
            not_enforced: report.not_enforced,
            ran_at: report.ran_at,
            items: report
                .items
                .iter()
                .map(|item| SecurityCheckBriefItem {
                    id: item.id.clone(),
                    layer: item.layer.clone(),
                    outcome: item.outcome,
                })
                .collect(),
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct RuntimeStatusResponse {
    pub backend: String,
    /// Static ownership shape of the backend's default boot. The active
    /// boot-time override is reported separately below because a running VM
    /// may have been started with an explicit experimental topology.
    pub network_ownership: String,
    pub control_channels: Vec<String>,
    pub host_held_network: bool,
    pub vsock: bool,
    pub save_restore: bool,
    pub snapshot_clone: bool,
    pub shared_folder: bool,
    pub gui_agent_support: bool,
    /// Persisted contract of the currently running boot. Absent means the VM
    /// is stopped, the backend predates boot contracts, or the record is not
    /// trusted; it never means "default" by inference.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub boot_network_mode: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub boot_control_transport: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub boot_network_ownership: Option<String>,
}

/// What the environment runs with, as its VM backend reports it — not
/// what was asked for when it was created.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct SpecsResponse {
    pub cpus: u32,
    pub memory_bytes: u64,
    pub disk_bytes: u64,
    /// Empty when the backend does not say.
    pub arch: String,
}

/// The environment itself, as far as the backend knows it. A `null` is a
/// fact it does not have; nothing stands in for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct EnvironmentResponse {
    /// What the owner named it. `null`: it has no name.
    pub name: Option<String>,
    /// The hostname it was provisioned with.
    pub hostname: Option<String>,
    /// `null` while the backend cannot be asked, or does not say.
    pub specs: Option<SpecsResponse>,
}

/// One of the four answers a fact can give, ordered from best to worst
/// so that the worst line decides the shield. Three are the design spec's
/// shield states; `Unknown` is for a fact the backend does not have, or
/// something still on its way — and it is never read as `Ok`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessState {
    Ok,
    Attention,
    Unknown,
    /// The agent's core work — working online — is blocked.
    Down,
}

/// What the interface should offer to do. One action per verdict.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessActionId {
    RefreshStatus,
    StartSetup,
    CreateEnvironment,
    StartEnvironment,
    RebuildEnvironment,
    Connect,
    Reconnect,
    Reauthorize,
    RunSecurityCheck,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReadinessAction {
    pub id: ReadinessActionId,
    pub label: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum ReadinessRowId {
    Environment,
    Network,
    SecurityCheck,
}

/// One line of the 「安全与连接」 panel. `evidence` holds only what the
/// backend really has.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReadinessRow {
    pub id: ReadinessRowId,
    pub state: ReadinessState,
    pub evidence: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub action: Option<ReadinessAction>,
}

/// The shield's verdict, decided in `readiness.rs` from facts the backend
/// really has. `environment_ready` on the status says only that onboarding
/// ended; this says whether the agent can work.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct ReadinessResponse {
    pub shield: ReadinessState,
    /// 「已就绪」, 「可用，N 项提醒」, or one short sentence of what is wrong.
    pub label: String,
    pub reason: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub action: Option<ReadinessAction>,
    /// Everything the user should know, in the order of the panel's
    /// lines.
    pub reminders: Vec<String>,
    pub rows: Vec<ReadinessRow>,
}

impl ReadinessResponse {
    /// Before anything was asked. Not `Ok`: no fact ever became a pass by
    /// being left out.
    pub fn unknown(label: &str, reason: &str) -> Self {
        Self {
            shield: ReadinessState::Unknown,
            label: label.to_owned(),
            reason: reason.to_owned(),
            action: None,
            reminders: Vec::new(),
            rows: Vec::new(),
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum FirstRunResumeStep {
    #[default]
    Welcome,
    Proxy,
    Creating,
    Recovery,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum FirstRunContinueStep {
    #[default]
    Setup,
    Up,
    Creating,
    Recovery,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
pub struct FirstRunView {
    pub resume_step: FirstRunResumeStep,
    pub after_proxy_step: FirstRunContinueStep,
}

impl FirstRunView {
    pub const CREATING: Self = Self {
        resume_step: FirstRunResumeStep::Creating,
        after_proxy_step: FirstRunContinueStep::Creating,
    };
    pub const RECOVERY: Self = Self {
        resume_step: FirstRunResumeStep::Recovery,
        after_proxy_step: FirstRunContinueStep::Recovery,
    };

    pub fn for_profile(has_selection: bool, has_created_environment: bool) -> Self {
        // A choice is persisted before verification finishes. Restore the
        // proxy page, not a step that assumes that the check passed.
        let resume_step = if has_selection || has_created_environment {
            FirstRunResumeStep::Proxy
        } else {
            FirstRunResumeStep::Welcome
        };
        let after_proxy_step = if has_created_environment {
            FirstRunContinueStep::Up
        } else {
            FirstRunContinueStep::Setup
        };
        Self {
            resume_step,
            after_proxy_step,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct StatusResponse {
    pub instance: String,
    pub configured: bool,
    pub setup_completed: bool,
    pub environment_ready: bool,
    /// True only when a loadable config and the completed-up marker agree;
    /// the first-run router and the frontend must share this single fact.
    pub onboarding_complete: bool,
    #[serde(default)]
    pub first_run: FirstRunView,
    pub up_in_flight: bool,
    pub setup_in_flight: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub config_error: Option<String>,
    /// Counts and selection are unavailable on an unknown store. Legacy
    /// fields retain their old zero/empty fallbacks in that case.
    #[serde(default)]
    pub store_state: StoreState,
    pub sources: usize,
    pub nodes: usize,
    pub selected: String,
    #[serde(default)]
    pub core_state: CoreState,
    /// Compatibility flag. Only true confirms a matching running service.
    pub core_running: bool,
    pub applied: bool,
    pub vm_running: bool,
    pub vm_state: VmState,
    /// Some(true/false) when the setup-pinned fingerprint exists and can be
    /// compared with the current config; None means "unknown", never "clean".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub config_drift: Option<bool>,
    pub readiness: ReadinessResponse,
    pub gate: GateStatusResponse,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub timezone: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub locale: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub route: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub exit: Option<ExitEvidenceResponse>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub exit_bind: Option<ExitPolicyStatus>,
    /// Latest completed security check, without its text (F-183): the report
    /// is `GET /api/security-check`, which asks for the token. Absent means
    /// never run, not clean.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub security: Option<SecurityCheckBrief>,
    /// Current VM backend descriptor plus any trusted active boot contract.
    /// This is additive runtime metadata for the VmRuntime migration, not a
    /// trust decision by itself.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub runtime: Option<RuntimeStatusResponse>,
    /// The environment itself: its name, its hostname, what it runs with.
    pub environment: EnvironmentResponse,
    /// Whether a sample taken since the gate daemon started left through
    /// an exit other than the one authorized. Scoped to the daemon's
    /// life: `false` says none did, not that the exit was checked now.
    /// Absent when no daemon is serving.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub exit_drift: Option<bool>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum CheckStageState {
    Passed,
    Failed,
    Skipped,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct CheckStage {
    pub id: String,
    pub state: CheckStageState,
    pub detail: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct CheckResponse {
    pub ok: bool,
    pub stages: Vec<CheckStage>,
    /// First failure summary kept at top level so older clients that only
    /// understand `{error}` still fail usefully instead of degrading to HTTP 409.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct NodeInfo {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub node_type: String,
    pub source: String,
    /// The ISO 3166-1 alpha-2 code the node's name says, when it says one
    /// thing. What the name claims — not where the node was checked to
    /// be. `null` when the name does not say, or says two things.
    pub region: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ImportRequest {
    pub name: String,
    pub url: String,
    #[serde(default)]
    pub host_download: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ImportPasteRequest {
    pub name: String,
    pub content: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ImportLocalRequest {
    pub path: String,
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ImportedResponse {
    pub ok: bool,
    pub nodes: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct LocalConfig {
    pub path: String,
    pub size: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct RemoveSourceRequest {
    pub name: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct RemovedResponse {
    pub ok: bool,
    pub name: String,
    /// How many nodes left with the source.
    pub nodes: usize,
    /// A core was running and was restarted without those nodes; one that
    /// was stopped is left stopped.
    pub core_restarted: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct SourceFailure {
    pub name: String,
    pub error: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "snake_case")]
pub enum RefreshStatus {
    NoSources,
    Completed,
    Partial,
    Failed,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct RefreshResponse {
    /// The batch finished. Read `status` for the outcome across subscriptions.
    pub ok: bool,
    pub status: RefreshStatus,
    pub refreshed: usize,
    pub failed: Vec<SourceFailure>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct SecurityCheckStateResponse {
    /// A check is running: `POST /api/security-check` attaches to it.
    pub running: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub run_id: Option<u64>,
    /// The last finished check, kept since the previous serve process too;
    /// `ran_at` says when. `null` until one has run.
    pub report: Option<SecurityCheckReport>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ScanLocalResponse {
    pub found: Vec<LocalConfig>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct SelectRequest {
    pub node: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct NetworkVerifyRequest {
    pub node: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct NetworkVerifyResponse {
    pub ok: bool,
    pub selected: String,
    pub ip: String,
    pub country: String,
    pub bound: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct ExitBindResponse {
    pub ip: String,
    pub country: String,
    pub bound: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct DesktopOpenRequest {
    pub instance: String,
    /// Browser mode is the default when native is omitted.
    #[serde(default)]
    pub native: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct DesktopLaunchRequest {
    pub id: String,
    pub instance: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct DesktopInstanceRequest {
    pub instance: String,
}

#[derive(Clone, Debug, Serialize, TS)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum HostUpdatePlan {
    Manual,
    Unconfirmed,
    Unchanged,
    Upgrade { candidate: String },
    Restart { installed: String },
}

#[derive(Clone, Debug, Serialize, TS)]
pub struct HostUpdateResponse {
    pub version: String,
    pub plan: HostUpdatePlan,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct DesktopOpenResponse {
    pub ok: bool,
    pub port: u16,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct DesktopStatusResponse {
    pub instance: String,
    pub open: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum DesktopInstaller {
    Current,
    Legacy,
    Unavailable,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum DisplayState {
    Current,
    Outdated,
    Missing,
    Unavailable,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum DesktopSource {
    System,
    Managed,
    Absent,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct DesktopAppStatus {
    pub id: String,
    pub installed: bool,
    pub source: DesktopSource,
    pub version: Option<String>,
    pub updatable: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct DesktopComponentsResponse {
    /// A failed X connection is distinct from a confirmed absent display.
    pub desktop_open: Option<bool>,
    pub installer: DesktopInstaller,
    pub revision: String,
    pub display: DisplayState,
    pub can_update: bool,
    pub message: String,
    pub apps: Vec<DesktopAppStatus>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct DesktopUpdateRequest {
    pub revision: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct AgentInfo {
    pub id: String,
    pub name: String,
    pub kind: String,
    pub installable: bool,
    pub updatable: bool,
    pub note: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct AgentIdRequest {
    pub id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct LocalModelRequest {
    pub id: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct LocalCodeRequest {
    pub instance: String,
    pub files: Vec<String>,
    pub task: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct CodeChange {
    pub name: String,
    pub diff: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct LocalCodeResponse {
    pub folder: String,
    pub changes: Vec<CodeChange>,
    pub gpu_mib: u32,
    pub edits: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct CodeAdoptRequest {
    pub instance: String,
    pub folder: String,
    pub name: String,
    pub sha256: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct CodeAdoptResponse {
    pub file: String,
}

// Keep each route strict: neither accepts URLs, credentials or arbitrary proxy hosts.
// ts-rs supports deny_unknown_fields on structs, not on the outer tagged enum.
#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct HostDirectDownload {}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct HostLoopbackDownload {
    pub port: std::num::NonZeroU16,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(tag = "route", rename_all = "lowercase")]
pub enum HostInstallRequest {
    Direct(HostDirectDownload),
    Loopback(HostLoopbackDownload),
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum HostWeightReview {
    Missing,
    Partial,
    Verified,
    Mismatch,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(deny_unknown_fields)]
pub struct HostModelStatus {
    pub total_mib: u32,
    pub free_mib: u32,
    pub runtime: bool,
    pub weight: bool,
    pub cached_mib: u32,
    pub busy: bool,
    #[serde(default)]
    pub recommendation: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct LocalModelInfo {
    pub id: String,
    pub name: String,
    pub size: String,
    pub installed: bool,
    pub acceleration: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct LocalModelsResponse {
    pub runtime: bool,
    pub runtime_cached_mib: u32,
    pub selected: String,
    pub models: Vec<LocalModelInfo>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct AgentDetectResponse {
    pub installed: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct AgentUpdateResponse {
    pub ok: bool,
    pub before: String,
    pub after: String,
    pub changed: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum MagpieState {
    Available,
    Partial,
    Empty,
    Unavailable,
    Unsupported,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct MagpieUsage {
    pub requests: Option<u64>,
    pub tokens: Option<u64>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct MagpieWindow {
    pub name: String,
    pub used_percent: Option<f64>,
    pub resets_at: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct MagpieQuota {
    pub provider: String,
    pub windows: Vec<MagpieWindow>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct MagpieSummaryResponse {
    pub usage_state: MagpieState,
    pub quota_state: MagpieState,
    pub usage: Option<MagpieUsage>,
    pub quotas: Vec<MagpieQuota>,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
#[serde(rename_all = "lowercase")]
pub enum DoctorStatus {
    Ok,
    Warn,
    Fail,
}

#[derive(Clone, Debug, Serialize, Deserialize, TS)]
pub struct DoctorCheck {
    pub status: DoctorStatus,
    pub name: String,
    pub detail: String,
}

pub fn error_json(error: impl Into<String>) -> serde_json::Value {
    serde_json::to_value(ErrorResponse {
        error: error.into(),
    })
    .expect("ErrorResponse serialization cannot fail")
}

pub fn json<T: Serialize>(value: &T) -> serde_json::Value {
    serde_json::to_value(value).expect("API response serialization cannot fail")
}

fn decl<T: TS>(out: &mut String, cfg: &ts_rs::Config) {
    out.push_str("export ");
    out.push_str(&T::decl(cfg));
    out.push_str("\n\n");
}

pub fn typescript_declarations() -> String {
    let cfg = ts_rs::Config::new().with_large_int("number");
    let mut out =
        "// 生成文件，勿手改。由 crates/creance/src/api.rs 经 ts-rs 生成。\n\n".to_owned();
    decl::<ErrorResponse>(&mut out, &cfg);
    decl::<OkResponse>(&mut out, &cfg);
    decl::<ConfigResetResponse>(&mut out, &cfg);
    decl::<InitResponse>(&mut out, &cfg);
    decl::<SetupRequest>(&mut out, &cfg);
    decl::<SetupProgressResponse>(&mut out, &cfg);
    decl::<AcceptedResponse>(&mut out, &cfg);
    decl::<Stage>(&mut out, &cfg);
    decl::<Category>(&mut out, &cfg);
    decl::<OperationFailure>(&mut out, &cfg);
    decl::<OperationError>(&mut out, &cfg);
    decl::<OperationAction>(&mut out, &cfg);
    decl::<OperationState>(&mut out, &cfg);
    decl::<OperationSummary>(&mut out, &cfg);
    decl::<RecentOperations>(&mut out, &cfg);
    decl::<StopResponse>(&mut out, &cfg);
    decl::<Event>(&mut out, &cfg);
    decl::<EventsResponse>(&mut out, &cfg);
    decl::<ApiGateState>(&mut out, &cfg);
    decl::<ApiWireState>(&mut out, &cfg);
    decl::<WireHealthResponse>(&mut out, &cfg);
    decl::<GateStatusResponse>(&mut out, &cfg);
    decl::<ExitEvidenceResponse>(&mut out, &cfg);
    decl::<ExitPolicyStatus>(&mut out, &cfg);
    decl::<VmState>(&mut out, &cfg);
    decl::<StoreState>(&mut out, &cfg);
    decl::<CoreState>(&mut out, &cfg);
    decl::<SecurityOutcome>(&mut out, &cfg);
    decl::<SecurityCheckItem>(&mut out, &cfg);
    decl::<SecurityCheckReport>(&mut out, &cfg);
    decl::<SecurityCheckBriefItem>(&mut out, &cfg);
    decl::<SecurityCheckBrief>(&mut out, &cfg);
    decl::<RuntimeStatusResponse>(&mut out, &cfg);
    decl::<ReadinessState>(&mut out, &cfg);
    decl::<ReadinessActionId>(&mut out, &cfg);
    decl::<ReadinessAction>(&mut out, &cfg);
    decl::<ReadinessRowId>(&mut out, &cfg);
    decl::<ReadinessRow>(&mut out, &cfg);
    decl::<ReadinessResponse>(&mut out, &cfg);
    decl::<SpecsResponse>(&mut out, &cfg);
    decl::<EnvironmentResponse>(&mut out, &cfg);
    decl::<FirstRunResumeStep>(&mut out, &cfg);
    decl::<FirstRunContinueStep>(&mut out, &cfg);
    decl::<FirstRunView>(&mut out, &cfg);
    decl::<StatusResponse>(&mut out, &cfg);
    decl::<CheckStageState>(&mut out, &cfg);
    decl::<CheckStage>(&mut out, &cfg);
    decl::<CheckResponse>(&mut out, &cfg);
    decl::<NodeInfo>(&mut out, &cfg);
    decl::<ImportRequest>(&mut out, &cfg);
    decl::<ImportPasteRequest>(&mut out, &cfg);
    decl::<ImportLocalRequest>(&mut out, &cfg);
    decl::<ImportedResponse>(&mut out, &cfg);
    decl::<LocalConfig>(&mut out, &cfg);
    decl::<ScanLocalResponse>(&mut out, &cfg);
    decl::<SelectRequest>(&mut out, &cfg);
    decl::<RemoveSourceRequest>(&mut out, &cfg);
    decl::<RemovedResponse>(&mut out, &cfg);
    decl::<SourceFailure>(&mut out, &cfg);
    decl::<RefreshStatus>(&mut out, &cfg);
    decl::<RefreshResponse>(&mut out, &cfg);
    decl::<SecurityCheckStateResponse>(&mut out, &cfg);
    decl::<NetworkVerifyRequest>(&mut out, &cfg);
    decl::<NetworkVerifyResponse>(&mut out, &cfg);
    decl::<ExitBindResponse>(&mut out, &cfg);
    decl::<DesktopOpenRequest>(&mut out, &cfg);
    decl::<DesktopLaunchRequest>(&mut out, &cfg);
    decl::<HostUpdatePlan>(&mut out, &cfg);
    decl::<HostUpdateResponse>(&mut out, &cfg);
    decl::<DesktopInstanceRequest>(&mut out, &cfg);
    decl::<DesktopOpenResponse>(&mut out, &cfg);
    decl::<DesktopStatusResponse>(&mut out, &cfg);
    decl::<DisplayState>(&mut out, &cfg);
    decl::<DesktopSource>(&mut out, &cfg);
    decl::<DesktopAppStatus>(&mut out, &cfg);
    decl::<DesktopInstaller>(&mut out, &cfg);
    decl::<DesktopComponentsResponse>(&mut out, &cfg);
    decl::<DesktopUpdateRequest>(&mut out, &cfg);
    decl::<AgentInfo>(&mut out, &cfg);
    decl::<AgentIdRequest>(&mut out, &cfg);
    decl::<LocalModelRequest>(&mut out, &cfg);
    decl::<HostDirectDownload>(&mut out, &cfg);
    decl::<HostLoopbackDownload>(&mut out, &cfg);
    decl::<HostInstallRequest>(&mut out, &cfg);
    decl::<HostWeightReview>(&mut out, &cfg);
    decl::<HostModelStatus>(&mut out, &cfg);
    decl::<CodeChange>(&mut out, &cfg);
    decl::<CodeAdoptRequest>(&mut out, &cfg);
    decl::<CodeAdoptResponse>(&mut out, &cfg);
    decl::<LocalCodeRequest>(&mut out, &cfg);
    decl::<LocalCodeResponse>(&mut out, &cfg);
    decl::<LocalModelInfo>(&mut out, &cfg);
    decl::<LocalModelsResponse>(&mut out, &cfg);
    decl::<AgentDetectResponse>(&mut out, &cfg);
    decl::<AgentUpdateResponse>(&mut out, &cfg);
    decl::<MagpieState>(&mut out, &cfg);
    decl::<MagpieUsage>(&mut out, &cfg);
    decl::<MagpieWindow>(&mut out, &cfg);
    decl::<MagpieQuota>(&mut out, &cfg);
    decl::<MagpieSummaryResponse>(&mut out, &cfg);
    decl::<DoctorStatus>(&mut out, &cfg);
    decl::<DoctorCheck>(&mut out, &cfg);
    // ts-rs emits inline-documented fields as `<field>, \n/** ... */`;
    // canonical generation trims those line-end spaces so generated output
    // itself can pass whitespace discipline without hand editing.
    out.lines()
        .map(str::trim_end)
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

pub fn typescript_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../ui/src/api/types.gen.ts")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_update_accepts_only_an_observed_revision() {
        for body in [
            r#"{}"#,
            r#"{"revision":"abc","path":"/tmp/foreign"}"#,
            r#"{"revision":"abc","command":"no"}"#,
        ] {
            assert!(serde_json::from_str::<DesktopUpdateRequest>(body).is_err());
        }
        assert!(typescript_declarations().contains("DesktopComponentsResponse"));
        assert!(typescript_declarations().contains("DesktopAppStatus"));
    }

    #[test]
    fn typescript_types_are_fresh() {
        let path = typescript_path();
        let generated = typescript_declarations();
        if std::env::var_os("CREANCE_WRITE_API_TYPES").is_some() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, generated).unwrap();
            return;
        }
        let committed = std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
        assert_eq!(committed, generated);
    }

    #[test]
    fn first_run_view_tracks_setup_without_treating_selection_as_verification() {
        use FirstRunContinueStep::{Setup, Up};
        use FirstRunResumeStep::{Proxy, Welcome};

        for (selected, created, resume_step, after_proxy_step) in [
            (false, false, Welcome, Setup),
            (true, false, Proxy, Setup),
            (false, true, Proxy, Up),
            (true, true, Proxy, Up),
        ] {
            assert_eq!(
                FirstRunView::for_profile(selected, created),
                FirstRunView {
                    resume_step,
                    after_proxy_step
                },
            );
        }
    }

    #[test]
    fn wire_shape_snapshots() {
        let status = StatusResponse {
            instance: "i".into(),
            configured: false,
            setup_completed: false,
            environment_ready: false,
            onboarding_complete: false,
            first_run: FirstRunView::default(),
            up_in_flight: false,
            setup_in_flight: false,
            config_error: None,
            store_state: StoreState::Empty,
            sources: 0,
            nodes: 0,
            selected: String::new(),
            core_state: CoreState::Unknown,
            core_running: false,
            applied: false,
            vm_running: false,
            vm_state: VmState::Missing,
            config_drift: None,
            readiness: ReadinessResponse::unknown("尚未设置", "还没有配置文件"),
            gate: GateStatusResponse {
                state: ApiGateState::Closed,
                reason: "gate daemon not running".into(),
                epoch: None,
                opened_at: 0,
                lease_remaining_s: 0,
                open_for_s: None,
                max_open_s: None,
                counts: None,
                wire: WireHealthResponse {
                    state: ApiWireState::Off,
                    detail: "gate daemon not running".into(),
                },
            },
            timezone: None,
            locale: None,
            route: None,
            exit: None,
            exit_bind: None,
            security: None,
            runtime: None,
            environment: EnvironmentResponse {
                name: None,
                hostname: None,
                specs: None,
            },
            exit_drift: None,
        };
        let v = serde_json::to_value(&status).unwrap();
        assert_eq!(
            v["gate"],
            serde_json::json!({
                "state":"closed",
                "reason":"gate daemon not running",
                "opened_at":0,
                "lease_remaining_s":0,
                "wire":{"state":"off","detail":"gate daemon not running"}
            })
        );
        assert_eq!(
            v["readiness"],
            serde_json::json!({
                "shield":"unknown",
                "label":"尚未设置",
                "reason":"还没有配置文件",
                "reminders":[],
                "rows":[]
            })
        );
        assert_eq!(v["onboarding_complete"], false);
        assert_eq!(v["up_in_flight"], false);
        assert_eq!(v["vm_state"], "missing");
        assert_eq!(v["store_state"], "empty");
        assert_eq!(v["core_state"], "unknown");
        assert!(v.get("config_drift").is_none());
        for absent in ["timezone", "locale", "route", "exit_drift"] {
            assert!(v.get(absent).is_none(), "{absent} must be absent");
        }
        // What is not known is said as null, not left out and not guessed.
        assert_eq!(
            v["environment"],
            serde_json::json!({"name": null, "hostname": null, "specs": null})
        );
        let named = StatusResponse {
            environment: EnvironmentResponse {
                name: Some("工作".into()),
                hostname: Some("h".into()),
                specs: Some(SpecsResponse {
                    cpus: 4,
                    memory_bytes: 8,
                    disk_bytes: 24,
                    arch: "aarch64".into(),
                }),
            },
            exit_drift: Some(false),
            ..status.clone()
        };
        let v = serde_json::to_value(&named).unwrap();
        assert_eq!(v["environment"]["specs"]["cpus"], 4);
        assert_eq!(v["environment"]["name"], "工作");
        assert_eq!(v["exit_drift"], false);
        let event = serde_json::to_value(Event {
            at: 1,
            action: "up".into(),
            ok: true,
            error: serde_json::Value::Null,
            failure: None,
            run_id: None,
        })
        .unwrap();
        assert!(event.get("run_id").is_none());
        assert!(
            serde_json::from_value::<AcceptedResponse>(serde_json::json!({"accepted":true}))
                .is_err()
        );
        let accepted = serde_json::to_value(AcceptedResponse {
            accepted: true,
            already_running: Some(true),
            run_id: 7,
        })
        .unwrap();
        assert_eq!(accepted["run_id"], 7);
        let node = serde_json::to_value(NodeInfo {
            id: "id".into(),
            name: "n".into(),
            node_type: "ss".into(),
            source: "s".into(),
            region: None,
        })
        .unwrap();
        assert_eq!(node["type"], "ss");
        assert!(node.get("node_type").is_none());
        assert_eq!(node["region"], serde_json::Value::Null);
    }
}
