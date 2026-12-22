//! Bounded receipts for numbered workbench operations. The OS lock decides
//! admission. A receipt can never authorize, resume or replay an operation.
use super::{ServeCtx, api_bytes, unix_now};
use crate::api::{
    ErrorResponse, OperationAction as Action, OperationState as State, OperationSummary,
    RecentOperations,
};
use crate::lifecycle::{Category, Failure, LifecycleGuard, Operation, Prepared, Stage};
use creance_vm::{private, vm};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::fs;
use std::io::{ErrorKind, Read};
use std::os::unix::fs::MetadataExt;
use std::path::Path;
use std::sync::Arc;

const LIMIT: usize = 32;
const MAX_BYTES: u64 = 32 * 1024;
const MAX_ID: u64 = (1 << 53) - 1;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct History {
    version: u8,
    entries: Vec<Entry>,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Entry {
    config: String,
    action: Action,
    run_id: u64,
    started_at: u64,
    outcome: Outcome,
}

// Persist only classified facts. Even a hand-edited file cannot inject text
// into the response, and a missing outcome never decodes as a success.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case", deny_unknown_fields)]
enum Outcome {
    Started,
    Succeeded {
        finished_at: u64,
    },
    Failed {
        finished_at: u64,
        stage: Stage,
        category: Category,
    },
}

impl Entry {
    fn finished_at(&self) -> Option<u64> {
        match self.outcome {
            Outcome::Started => None,
            Outcome::Succeeded { finished_at } | Outcome::Failed { finished_at, .. } => {
                Some(finished_at)
            }
        }
    }

    fn summary(&self, active: Option<&Running>) -> OperationSummary {
        let (state, phase, failure, next_step) = match self.outcome {
            Outcome::Started => match active {
                Some(worker) => (
                    State::Running,
                    worker.phase(),
                    None,
                    "等待本次操作结束。".into(),
                ),
                None => (
                    State::Unknown,
                    "unknown".into(),
                    None,
                    "未能确认本次操作结果。请核对环境和磁盘状态，避免重复执行。".into(),
                ),
            },
            Outcome::Succeeded { .. } => (
                State::Succeeded,
                "done".into(),
                None,
                "请刷新查看当前环境状态。".into(),
            ),
            Outcome::Failed {
                stage, category, ..
            } => {
                let failure = Failure::new(stage, category, "").public();
                let phase = serde_json::to_value(stage)
                    .ok()
                    .and_then(|v| v.as_str().map(String::from))
                    .unwrap_or_else(|| "failed".into());
                let next = failure.next_step.clone();
                (State::Failed, phase, Some(failure), next)
            }
        };
        OperationSummary {
            action: self.action,
            run_id: self.run_id,
            state,
            started_at: self.started_at,
            finished_at: self.finished_at(),
            phase,
            next_step,
            retryable: failure.as_ref().is_some_and(|f| f.retryable),
            failure,
        }
    }
}

fn storage() -> Failure {
    Failure::new(
        Stage::Record,
        Category::Storage,
        "无法确认操作记录，请核对环境状态。",
    )
}

fn path(ctx: &ServeCtx) -> String {
    creance_vm::paths::join(&vm::state_dir(&ctx.profile), "operations.json")
}

fn config_tag(ctx: &ServeCtx) -> Result<String, Failure> {
    // Normalize the directory, preserving the selected configuration name
    // even when the config is missing or a different file is a symlink.
    let profile = fs::canonicalize(&ctx.profile).map_err(|_| storage())?;
    let name = Path::new(&ctx.config_path)
        .file_name()
        .ok_or_else(storage)?;
    Ok(hex::encode(Sha256::digest(
        profile.join(name).as_os_str().as_encoded_bytes(),
    )))
}

fn timestamp() -> Result<u64, Failure> {
    let now = unix_now();
    (1..=MAX_ID)
        .contains(&now)
        .then_some(now)
        .ok_or_else(storage)
}

impl History {
    fn read(path: &str) -> Result<Self, Failure> {
        let empty = || {
            Ok(Self {
                version: 1,
                entries: vec![],
            })
        };
        let parent = Path::new(path).parent().ok_or_else(storage)?;
        match parent.symlink_metadata() {
            Ok(m) if m.is_dir() && m.uid() == private::current_uid() => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return empty(),
            _ => return Err(storage()),
        }
        let before = match fs::symlink_metadata(path) {
            Ok(m)
                if m.is_file()
                    && m.nlink() == 1
                    && m.uid() == private::current_uid()
                    && m.mode() & 0o077 == 0
                    && m.len() <= MAX_BYTES =>
            {
                m
            }
            Err(e) if e.kind() == ErrorKind::NotFound => return empty(),
            _ => return Err(storage()),
        };
        let file = fs::File::open(path).map_err(|_| storage())?;
        let held = file.metadata().map_err(|_| storage())?;
        if (before.dev(), before.ino()) != (held.dev(), held.ino()) {
            return Err(storage());
        }
        let mut bytes = Vec::new();
        file.take(MAX_BYTES + 1)
            .read_to_end(&mut bytes)
            .map_err(|_| storage())?;
        if bytes.len() as u64 > MAX_BYTES {
            return Err(storage());
        }
        let data: Self = serde_json::from_slice(&bytes).map_err(|_| storage())?;
        let mut ids = std::collections::HashSet::new();
        if data.version != 1
            || data.entries.len() > LIMIT
            || data.entries.iter().any(|r| {
                r.config.len() != 64
                    || !r.config.bytes().all(|c| c.is_ascii_hexdigit())
                    || !(1..=MAX_ID).contains(&r.run_id)
                    || !ids.insert(r.run_id)
                    || !(1..=MAX_ID).contains(&r.started_at)
                    || r.finished_at()
                        .is_some_and(|end| end < r.started_at || end > MAX_ID)
            })
        {
            return Err(storage());
        }
        Ok(data)
    }

    fn write(&self, path: &str) -> Result<(), Failure> {
        let bytes = serde_json::to_vec(self).map_err(|_| storage())?;
        creance_vm::write_private_atomic(path, &bytes).map_err(|_| storage())
    }
}

// A process nonce + per-slot counter repeats across workbenches. Use fresh
// JS-exact IDs, checking every retained receipt under the same writer lock.
pub(super) fn fresh_id() -> u64 {
    u64::from_str_radix(&creance_vm::token()[..13], 16)
        .expect("hex token")
        .max(1)
}

pub(super) struct Running {
    _guard: Arc<LifecycleGuard>,
    path: String,
    entry: Entry,
    previous_phase: Option<fs::File>,
}

fn marker(path: &Path) -> Option<(u64, u64)> {
    let m = path.symlink_metadata().ok()?;
    (m.is_file() && m.nlink() == 1 && m.len() < 64).then(|| (m.dev(), m.ino()))
}

impl Running {
    pub(super) fn begin(
        ctx: &ServeCtx,
        prepared: &Prepared,
    ) -> Result<(u64, Option<Self>), Failure> {
        let action = match prepared.operation() {
            Operation::Setup { .. } => Action::Setup,
            Operation::Up => Action::Up,
            Operation::SecurityCheck => Action::SecurityCheck,
            Operation::Stop { .. } => Action::Stop,
            _ => unreachable!("only numbered HTTP operations have receipts"),
        };
        // An emergency stop must not add a file to a pending identity
        // transaction. That transaction owns both old and candidate history.
        if action == Action::Stop && crate::cmds::require_settled(&ctx.profile).is_err() {
            return Ok((fresh_id(), None));
        }
        let path = path(ctx);
        let mut history = History::read(&path)?;
        let mut run_id = fresh_id();
        while history.entries.iter().any(|r| r.run_id == run_id) {
            run_id = fresh_id();
        }
        let entry = Entry {
            config: config_tag(ctx)?,
            action,
            run_id,
            started_at: timestamp()?,
            outcome: Outcome::Started,
        };
        history.entries.insert(0, entry.clone());
        history.entries.truncate(LIMIT);
        history.write(&path)?;
        // Holding the old inode prevents reuse between successive renames.
        let progress = Path::new(&path).with_file_name("setup-progress");
        let previous_phase = if action == Action::Setup && marker(&progress).is_some() {
            fs::File::open(progress).ok()
        } else {
            None
        };
        Ok((
            run_id,
            Some(Self {
                _guard: prepared.retain_guard(),
                path,
                entry,
                previous_phase,
            }),
        ))
    }

    fn phase(&self) -> String {
        if self.entry.action == Action::Setup {
            // Setup publishes markers by rename. Never reuse a preexisting
            // marker or draw a terminal conclusion from a phase.
            let path = Path::new(&self.path).with_file_name("setup-progress");
            let previous = self
                .previous_phase
                .as_ref()
                .and_then(|f| f.metadata().ok())
                .map(|m| (m.dev(), m.ino()));
            let mut phase = String::new();
            if marker(&path).is_some_and(|id| Some(id) != previous)
                && let Ok(file) = fs::File::open(path)
                && file.take(64).read_to_string(&mut phase).is_ok()
                && matches!(
                    phase.as_str(),
                    "validating"
                        | "preparing"
                        | "creating"
                        | "downloading-image"
                        | "creating-disk"
                        | "finalizing"
                )
            {
                return phase;
            }
        }
        "running".into()
    }

    pub(super) fn finish(&self, failure: Option<&Failure>) -> Result<(), Failure> {
        let mut history = History::read(&self.path)?;
        let entry = history
            .entries
            .first_mut()
            .filter(|e| **e == self.entry)
            .ok_or_else(storage)?;
        let finished_at = timestamp()?.max(entry.started_at);
        entry.outcome = match failure {
            None => Outcome::Succeeded { finished_at },
            Some(e) => {
                let f = e.public();
                Outcome::Failed {
                    finished_at,
                    stage: f.stage,
                    category: f.category,
                }
            }
        };
        history.write(&self.path)
    }
}

pub(super) fn matches(path: &str) -> bool {
    path == "/api/operations" || path.starts_with("/api/operations/")
}

pub(super) fn query(ctx: &ServeCtx, route: &str) -> (u16, &'static str, Vec<u8>) {
    let unavailable = || {
        api_bytes(
            503,
            &ErrorResponse {
                error: "暂时无法核对操作记录，请检查环境状态。".into(),
            },
        )
    };
    let missing = || {
        api_bytes(
            404,
            &ErrorResponse {
                error: "未找到该次操作，请核对环境状态。".into(),
            },
        )
    };
    let filter = if route == "/api/operations" {
        None
    } else {
        let Some((action, id)) = route
            .strip_prefix("/api/operations/")
            .and_then(|s| s.split_once('/'))
        else {
            return missing();
        };
        let Ok(action) = serde_json::from_value::<Action>(serde_json::Value::String(action.into()))
        else {
            return missing();
        };
        let Ok(run_id) = id.parse::<u64>() else {
            return missing();
        };
        if !(1..=MAX_ID).contains(&run_id) || id != run_id.to_string() {
            return missing();
        }
        Some((action, run_id))
    };
    // Snapshot local ownership and disk together. No other process's lock
    // (including another CLI command) proves that this particular run lives.
    let slots = [
        &ctx.setup_state,
        &ctx.up_state,
        &ctx.check_state,
        &ctx.stop_state,
    ]
    .map(|s| s.lock().unwrap_or_else(|e| e.into_inner()));
    if crate::cmds::require_settled(&ctx.profile).is_err() {
        return unavailable();
    }
    let Ok(history) = History::read(&path(ctx)) else {
        return unavailable();
    };
    let Ok(tag) = config_tag(ctx) else {
        return unavailable();
    };
    let operations = history
        .entries
        .iter()
        .filter(|entry| {
            entry.config == tag && filter.is_none_or(|key| key == (entry.action, entry.run_id))
        })
        .map(|entry| {
            let worker = slots
                .iter()
                .filter_map(|s| s.record.as_ref())
                .find(|r| r.entry == *entry);
            entry.summary(worker)
        })
        .collect::<Vec<_>>();
    if filter.is_some() {
        operations
            .first()
            .map_or_else(missing, |summary| api_bytes(200, summary))
    } else {
        api_bytes(200, &RecentOperations { operations })
    }
}
