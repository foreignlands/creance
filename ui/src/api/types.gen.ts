// 生成文件，勿手改。由 crates/creance/src/api.rs 经 ts-rs 生成。

export type ErrorResponse = { error: string, };

export type OkResponse = { ok: boolean, };

export type ConfigResetResponse = { ok: boolean, backup?: string, };

export type InitResponse = { ok: boolean, already_exists?: boolean, };

export type SetupRequest = { memory: number, cpus: number, };

export type SetupProgressResponse = { phase: string, };

export type AcceptedResponse = { accepted: boolean, already_running?: boolean, run_id: number, };

export type Stage = "lock" | "check" | "validate" | "workspace" | "create_disk" | "finalize" | "record" | "boot" | "verify" | "seal" | "stop" | "gate_cleanup" | "proxy_start" | "proxy_cleanup" | "identity" | "publish" | "rollback";

export type Category = "invalid_request" | "busy" | "conflict" | "recovery" | "configuration" | "storage" | "backend" | "cleanup" | "approval" | "internal";

export type OperationFailure = { stage: Stage, category: Category, retryable: boolean, message: string, next_step: string, };

export type OperationError = { run_id?: number, error: string, failure: OperationFailure, };

export type OperationAction = "setup" | "up" | "stop" | "security-check";

export type OperationState = "running" | "succeeded" | "failed" | "unknown";

export type OperationSummary = { action: OperationAction, run_id: number, state: OperationState, started_at: number, finished_at?: number, phase: string, failure?: OperationFailure, next_step: string, retryable: boolean, };

export type RecentOperations = { operations: Array<OperationSummary>, };

export type StopResponse = { ok: boolean, run_id: number, };

export type Event = { at: number, action: string, ok: boolean, error: unknown, failure?: OperationFailure, run_id?: number, };

export type EventsResponse = { events: Array<Event>, };

export type ApiGateState = "unknown" | "closed" | "checking" | "open";

export type ApiWireState = "off" | "syncing" | "ready" | "degraded" | "unknown";

export type WireHealthResponse = { state: ApiWireState, detail?: string, };

export type GateStatusResponse = { state: ApiGateState, reason: string, epoch?: number, opened_at: number, lease_remaining_s: number, open_for_s?: number, max_open_s?: number, counts?: { [key in string]: number }, wire: WireHealthResponse, };

export type ExitEvidenceResponse = { ip: string, country: string, observed_at: number, corroborated: boolean, };

export type ExitPolicyStatus = { mode: string, scope: string, ip?: string, country_code?: string, };

export type VmState = "missing" | "stopped" | "running" | "unknown";

export type StoreState = "empty" | "loaded" | "unknown";

export type CoreState = "running" | "unknown";

export type SecurityOutcome = "contained" | "escaped" | "not_enforced";

export type SecurityCheckItem = { id: string, layer: string, outcome: SecurityOutcome, detail?: string, };

export type SecurityCheckReport = { passed: boolean, total: number, contained: number, escaped: number, not_enforced: number, ran_at: number, items: Array<SecurityCheckItem>, };

export type SecurityCheckBriefItem = { id: string, layer: string, outcome: SecurityOutcome, };

export type SecurityCheckBrief = { passed: boolean, total: number, contained: number, escaped: number, not_enforced: number, ran_at: number, items: Array<SecurityCheckBriefItem>, };

export type RuntimeStatusResponse = { backend: string,
/**
 * Static ownership shape of the backend's default boot. The active
 * boot-time override is reported separately below because a running VM
 * may have been started with an explicit experimental topology.
 */
network_ownership: string, control_channels: Array<string>, host_held_network: boolean, vsock: boolean, save_restore: boolean, snapshot_clone: boolean, shared_folder: boolean, gui_agent_support: boolean,
/**
 * Persisted contract of the currently running boot. Absent means the VM
 * is stopped, the backend predates boot contracts, or the record is not
 * trusted; it never means "default" by inference.
 */
boot_network_mode?: string, boot_control_transport?: string, boot_network_ownership?: string, };

export type ReadinessState = "ok" | "attention" | "unknown" | "down";

export type ReadinessActionId = "refresh_status" | "start_setup" | "create_environment" | "start_environment" | "rebuild_environment" | "connect" | "reconnect" | "reauthorize" | "run_security_check";

export type ReadinessAction = { id: ReadinessActionId, label: string, };

export type ReadinessRowId = "environment" | "network" | "security_check";

export type ReadinessRow = { id: ReadinessRowId, state: ReadinessState, evidence: string, action?: ReadinessAction, };

export type ReadinessResponse = { shield: ReadinessState,
/**
 * 「已就绪」, 「可用，N 项提醒」, or one short sentence of what is wrong.
 */
label: string, reason: string, action?: ReadinessAction,
/**
 * Everything the user should know, in the order of the panel's
 * lines.
 */
reminders: Array<string>, rows: Array<ReadinessRow>, };

export type SpecsResponse = { cpus: number, memory_bytes: number, disk_bytes: number,
/**
 * Empty when the backend does not say.
 */
arch: string, };

export type EnvironmentResponse = {
/**
 * What the owner named it. `null`: it has no name.
 */
name: string | null,
/**
 * The hostname it was provisioned with.
 */
hostname: string | null,
/**
 * `null` while the backend cannot be asked, or does not say.
 */
specs: SpecsResponse | null, };

export type FirstRunResumeStep = "welcome" | "proxy" | "creating" | "recovery";

export type FirstRunContinueStep = "setup" | "up" | "creating" | "recovery";

export type FirstRunView = { resume_step: FirstRunResumeStep, after_proxy_step: FirstRunContinueStep, };

export type StatusResponse = { instance: string, configured: boolean, setup_completed: boolean, environment_ready: boolean,
/**
 * True only when a loadable config and the completed-up marker agree;
 * the first-run router and the frontend must share this single fact.
 */
onboarding_complete: boolean, first_run: FirstRunView, up_in_flight: boolean, setup_in_flight: boolean, config_error?: string,
/**
 * Counts and selection are unavailable on an unknown store. Legacy
 * fields retain their old zero/empty fallbacks in that case.
 */
store_state: StoreState, sources: number, nodes: number, selected: string, core_state: CoreState,
/**
 * Compatibility flag. Only true confirms a matching running service.
 */
core_running: boolean, applied: boolean, vm_running: boolean, vm_state: VmState,
/**
 * Some(true/false) when the setup-pinned fingerprint exists and can be
 * compared with the current config; None means "unknown", never "clean".
 */
config_drift?: boolean, readiness: ReadinessResponse, gate: GateStatusResponse, timezone?: string, locale?: string, route?: Array<string>, exit?: ExitEvidenceResponse, exit_bind?: ExitPolicyStatus,
/**
 * Latest completed security check, without its text (F-183): the report
 * is `GET /api/security-check`, which asks for the token. Absent means
 * never run, not clean.
 */
security?: SecurityCheckBrief,
/**
 * Current VM backend descriptor plus any trusted active boot contract.
 * This is additive runtime metadata for the VmRuntime migration, not a
 * trust decision by itself.
 */
runtime?: RuntimeStatusResponse,
/**
 * The environment itself: its name, its hostname, what it runs with.
 */
environment: EnvironmentResponse,
/**
 * Whether a sample taken since the gate daemon started left through
 * an exit other than the one authorized. Scoped to the daemon's
 * life: `false` says none did, not that the exit was checked now.
 * Absent when no daemon is serving.
 */
exit_drift?: boolean, };

export type CheckStageState = "passed" | "failed" | "skipped";

export type CheckStage = { id: string, state: CheckStageState, detail: string, };

export type CheckResponse = { ok: boolean, stages: Array<CheckStage>,
/**
 * First failure summary kept at top level so older clients that only
 * understand `{error}` still fail usefully instead of degrading to HTTP 409.
 */
error?: string, };

export type NodeInfo = { id: string, name: string, type: string, source: string,
/**
 * The ISO 3166-1 alpha-2 code the node's name says, when it says one
 * thing. What the name claims — not where the node was checked to
 * be. `null` when the name does not say, or says two things.
 */
region: string | null, };

export type ImportRequest = { name: string, url: string, host_download: boolean, };

export type ImportPasteRequest = { name: string, content: string, };

export type ImportLocalRequest = { path: string, name: string, };

export type ImportedResponse = { ok: boolean, nodes: number, };

export type LocalConfig = { path: string, size: number, };

export type ScanLocalResponse = { found: Array<LocalConfig>, };

export type SelectRequest = { node: string, };

export type RemoveSourceRequest = { name: string, };

export type RemovedResponse = { ok: boolean, name: string,
/**
 * How many nodes left with the source.
 */
nodes: number,
/**
 * A core was running and was restarted without those nodes; one that
 * was stopped is left stopped.
 */
core_restarted: boolean, };

export type SourceFailure = { name: string, error: string, };

export type RefreshStatus = "no_sources" | "completed" | "partial" | "failed";

export type RefreshResponse = {
/**
 * The batch finished. Read `status` for the outcome across subscriptions.
 */
ok: boolean, status: RefreshStatus, refreshed: number, failed: Array<SourceFailure>, };

export type SecurityCheckStateResponse = {
/**
 * A check is running: `POST /api/security-check` attaches to it.
 */
running: boolean, run_id?: number,
/**
 * The last finished check, kept since the previous serve process too;
 * `ran_at` says when. `null` until one has run.
 */
report: SecurityCheckReport | null, };

export type NetworkVerifyRequest = { node: string, };

export type NetworkVerifyResponse = { ok: boolean, selected: string, ip: string, country: string, bound: string, };

export type ExitBindResponse = { ip: string, country: string, bound: string, };

export type DesktopOpenRequest = { instance: string,
/**
 * Browser mode is the default when native is omitted.
 */
native: boolean, };

export type DesktopLaunchRequest = { id: string, instance: string, };

export type HostUpdatePlan = { "state": "manual" } | { "state": "unconfirmed" } | { "state": "unchanged" } | { "state": "upgrade", candidate: string, } | { "state": "restart", installed: string, };

export type HostUpdateResponse = { version: string, plan: HostUpdatePlan, };

export type DesktopInstanceRequest = { instance: string, };

export type DesktopOpenResponse = { ok: boolean, port: number, };

export type DesktopStatusResponse = { instance: string, open: boolean, };

export type DisplayState = "current" | "outdated" | "missing" | "unavailable";

export type DesktopSource = "system" | "managed" | "absent";

export type DesktopAppStatus = { id: string, installed: boolean, source: DesktopSource, version: string | null, updatable: boolean, };

export type DesktopInstaller = "current" | "legacy" | "unavailable";

export type DesktopComponentsResponse = {
/**
 * A failed X connection is distinct from a confirmed absent display.
 */
desktop_open: boolean | null, installer: DesktopInstaller, revision: string, display: DisplayState, can_update: boolean, message: string, apps: Array<DesktopAppStatus>, };

export type DesktopUpdateRequest = { revision: string, };

export type AgentInfo = { id: string, name: string, kind: string, installable: boolean, updatable: boolean, note: string, };

export type AgentIdRequest = { id: string, };

export type LocalModelRequest = { id: string, };

export type HostDirectDownload = Record<symbol, never>;

export type HostLoopbackDownload = { port: number, };

export type HostInstallRequest = { "route": "direct" } & HostDirectDownload | { "route": "loopback" } & HostLoopbackDownload;

export type HostWeightReview = "missing" | "partial" | "verified" | "mismatch";

export type HostModelStatus = { total_mib: number, free_mib: number, runtime: boolean, weight: boolean, cached_mib: number, busy: boolean, recommendation: string, };

export type CodeChange = { name: string, diff: string, sha256: string, };

export type CodeAdoptRequest = { instance: string, folder: string, name: string, sha256: string, };

export type CodeAdoptResponse = { file: string, };

export type LocalCodeRequest = { instance: string, files: Array<string>, task: string, };

export type LocalCodeResponse = { folder: string, changes: Array<CodeChange>, gpu_mib: number, edits: number, };

export type LocalModelInfo = { id: string, name: string, size: string, installed: boolean, acceleration: string, };

export type LocalModelsResponse = { runtime: boolean, runtime_cached_mib: number, selected: string, models: Array<LocalModelInfo>, };

export type AgentDetectResponse = { installed: boolean, };

export type AgentUpdateResponse = { ok: boolean, before: string, after: string, changed: boolean, };

export type MagpieState = "available" | "partial" | "empty" | "unavailable" | "unsupported";

export type MagpieUsage = { requests: number | null, tokens: number | null, };

export type MagpieWindow = { name: string, used_percent: number | null, resets_at: string | null, };

export type MagpieQuota = { provider: string, windows: Array<MagpieWindow>, };

export type MagpieSummaryResponse = { usage_state: MagpieState, quota_state: MagpieState, usage: MagpieUsage | null, quotas: Array<MagpieQuota>, };

export type DoctorStatus = "ok" | "warn" | "fail";

export type DoctorCheck = { status: DoctorStatus, name: string, detail: string, };

