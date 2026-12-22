//! Cross-process lifecycle exclusion for setup/up/stop and in-place identity changes.
//!
//! serve already deduplicates in-flight jobs inside one process, but the CLI
//! and any number of serve processes can still act on the same profile at the
//! same time. The authoritative boundary therefore lives in the command layer
//! itself: every lifecycle mutation first takes the profile's OS file lock.
//! The lock is held for the whole command, including the minutes-long async
//! setup/up worker. It is released automatically if the process dies.

use std::fs::{File, OpenOptions};
use std::io;
use std::os::unix::fs::{MetadataExt, OpenOptionsExt};
use std::path::Path;

mod failure;
use creance_vm::{config, vm};
pub use failure::{Category, Failure, OperationFailure, Stage};
use std::panic::{AssertUnwindSafe, catch_unwind};

/// Capture the selected config once at an entry point. A profile is always
/// its parent, even when the file has a non-default name.
#[derive(Clone, Debug)]
pub struct Environment {
    profile: String,
    config_path: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Operation {
    Init,
    Setup { memory: u32, cpus: u32 },
    Up,
    SecurityCheck,
    ProxyStart,
    ProxyStop,
    Stop { keep_proxy: bool },
    IdentityReset { memory: u32, cpus: u32 },
    PersonaUse { name: String },
}

impl Operation {
    fn label(&self) -> &'static str {
        match self {
            Self::Init => "init",
            Self::Setup { .. } => "setup",
            Self::Up => "up",
            Self::SecurityCheck => "security-check",
            Self::ProxyStart => "proxy-start",
            Self::ProxyStop => "proxy-stop",
            Self::Stop { .. } => "stop",
            Self::IdentityReset { .. } => "identity-reset",
            Self::PersonaUse { .. } => "persona-use",
        }
    }

    fn stage(&self) -> Stage {
        match self {
            Self::Init => Stage::Validate,
            Self::Setup { .. } => Stage::CreateDisk,
            Self::Up => Stage::Boot,
            Self::SecurityCheck => Stage::Check,
            Self::ProxyStart => Stage::ProxyStart,
            Self::ProxyStop => Stage::ProxyCleanup,
            Self::Stop { .. } => Stage::Stop,
            Self::IdentityReset { .. } | Self::PersonaUse { .. } => Stage::Identity,
        }
    }
}

/// A target cannot be constructed or copied independently of its OS lock.
pub(crate) struct Target {
    _guard: std::sync::Arc<LifecycleGuard>,
    pub(crate) profile: String,
    pub(crate) config_path: String,
    pub(crate) workspace: String,
    pub(crate) instance: String,
}

pub(crate) struct Prepared {
    target: Target,
    operation: Operation,
}

impl Environment {
    pub fn current() -> Self {
        Self::from_config(config::config_path())
    }

    pub fn from_config(config_path: impl Into<String>) -> Self {
        let config_path = config_path.into();
        let profile = Path::new(&config_path)
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."))
            .to_string_lossy()
            .into_owned();
        Self {
            profile,
            config_path,
        }
    }

    pub fn profile(&self) -> &str {
        &self.profile
    }
    pub fn config_path(&self) -> &str {
        &self.config_path
    }

    /// A separate lock for the window, held even before setup creates a config.
    /// Existing profile permissions and lifecycle locks are left alone.
    pub fn desktop_lock(&self) -> Result<LifecycleGuard, Failure> {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(&self.profile)
            .map_err(|e| Failure::new(Stage::Lock, Category::Storage, e.to_string()))?;
        try_exclusive(
            &creance_vm::paths::join(&self.profile, "app.lock"),
            "desktop",
        )
    }

    pub(crate) fn bound(profile: &str, config_path: &str) -> Result<Self, Failure> {
        let env = Self::from_config(config_path);
        if Path::new(profile) != Path::new(env.profile()) {
            return Err(Failure::new(
                Stage::Validate,
                Category::Configuration,
                "环境目录与配置路径不一致。",
            ));
        }
        Ok(env)
    }

    pub(crate) fn lock(&self, label: &str) -> Result<Target, Failure> {
        if Path::new(&self.config_path).file_name().is_none() {
            return Err(Failure::new(
                Stage::Validate,
                Category::Configuration,
                "环境配置路径无效。",
            ));
        }
        let guard = lock_profile(&self.profile, label)?;
        let workspace = vm::environment_dir(&self.profile);
        let instance = vm::instance_name(&self.profile, &workspace);
        Ok(Target {
            _guard: std::sync::Arc::new(guard),
            profile: self.profile.clone(),
            config_path: self.config_path.clone(),
            workspace,
            instance,
        })
    }

    /// Configuration writers must not pick up a partial identity. Only
    /// explicit shutdown is allowed to operate on a pending journal.
    pub(crate) fn writer(&self, label: &str) -> Result<Target, Failure> {
        let target = self.lock(label)?;
        crate::cmds::require_settled(&target.profile).map_err(|e| {
            let stage = if e == creance_vm::config::PROXY_RECOVERY {
                Stage::ProxyStart
            } else {
                Stage::Identity
            };
            Failure::new(stage, Category::Recovery, e)
        })?;
        Ok(target)
    }

    /// Admission precedes an HTTP 202. Transfer the permit into the worker,
    /// never reacquire it there or read a new process default.
    pub(crate) fn prepare(&self, operation: Operation) -> Result<Prepared, Failure> {
        guarded(Stage::Validate, || {
            // Initializing a profile makes its directory private. Never
            // adopt the current directory for a bare config file name.
            if operation == Operation::Init && Path::new(&self.profile).file_name().is_none() {
                return Err(Failure::new(
                    Stage::Validate,
                    Category::Configuration,
                    "请为新环境指定独立配置目录。",
                ));
            }
            let target = match operation {
                Operation::Stop { .. } | Operation::ProxyStop => self.lock(operation.label())?,
                _ => self.writer(operation.label())?,
            };
            crate::cmds::validate(&target, &operation)?;
            Ok(Prepared { target, operation })
        })
    }

    pub fn execute(&self, operation: Operation) -> Result<(), Failure> {
        self.prepare(operation)?.run()
    }
}

impl Prepared {
    pub(crate) fn operation(&self) -> &Operation {
        &self.operation
    }

    /// Keep exclusion until the caller publishes the outcome. Only the
    /// original Target can run the operation.
    pub(crate) fn retain_guard(&self) -> std::sync::Arc<LifecycleGuard> {
        self.target._guard.clone()
    }

    pub(crate) fn run(self) -> Result<(), Failure> {
        guarded(self.operation.stage(), || {
            crate::cmds::execute(self.target, self.operation)
        })
    }
}

fn guarded<T>(stage: Stage, action: impl FnOnce() -> Result<T, Failure>) -> Result<T, Failure> {
    catch_unwind(AssertUnwindSafe(action)).unwrap_or_else(|_| {
        Err(Failure::new(
            stage,
            Category::Internal,
            "环境操作异常中断，请核对状态。",
        ))
    })
}

pub(crate) fn run_cli(operation: Operation) -> i32 {
    match Environment::current().execute(operation) {
        Ok(()) => 0,
        Err(failure) => {
            eprintln!("{failure}");
            failure.exit_code()
        }
    }
}

#[derive(Debug)]
pub struct LifecycleGuard {
    file: File,
}

impl Drop for LifecycleGuard {
    fn drop(&mut self) {
        let _ = fs4::FileExt::unlock(&self.file);
    }
}

/// Never write through a lock path. A new lock is created exclusively,
/// and an existing lock must have one name and be a regular file.
fn open_lock(path: &Path, create: bool) -> io::Result<File> {
    let invalid = || io::Error::other("expected a single regular lifecycle lock file");
    let mut options = OpenOptions::new();
    options.read(true).write(create);
    match path.symlink_metadata() {
        Ok(m) if m.is_file() && m.nlink() == 1 => {}
        Ok(_) => return Err(invalid()),
        Err(e) if create && e.kind() == io::ErrorKind::NotFound => {
            options.create_new(true).mode(0o600);
        }
        Err(e) => return Err(e),
    }
    let file = options.open(path)?;
    // A directory entry can change between the initial check and open.
    let held = file.metadata()?;
    let current = path.symlink_metadata()?;
    if !held.is_file()
        || held.nlink() != 1
        || !current.is_file()
        || current.nlink() != 1
        || (held.dev(), held.ino()) != (current.dev(), current.ino())
    {
        return Err(invalid());
    }
    Ok(file)
}

/// A read-only hint for the first-run page. Never create the state directory
/// or write lock metadata from a status request. A writer still has to acquire
/// its own exclusive lock regardless of this answer.
pub(crate) fn idle(profile: &str) -> bool {
    let path = Path::new(&creance_vm::vm::state_dir(profile)).join("lifecycle.lock");
    match open_lock(&path, false) {
        Err(e) => e.kind() == io::ErrorKind::NotFound,
        Ok(file) => fs4::FileExt::try_lock_shared(&file).is_ok(),
    }
}

/// The OS lock alone controls exclusion. Older diagnostic text is ignored
/// and preserved, even when the process named in it no longer exists.
pub fn acquire(profile: &str, operation: &str) -> Result<LifecycleGuard, String> {
    lock_profile(profile, operation).map_err(|e| e.to_string())
}

fn lock_profile(profile: &str, operation: &str) -> Result<LifecycleGuard, Failure> {
    let state = creance_vm::vm::state_dir(profile);
    creance_vm::private::ensure_private_dir(&state)
        .map_err(|e| Failure::new(Stage::Lock, Category::Storage, e.to_string()))?;
    let path = creance_vm::paths::join(&state, "lifecycle.lock");
    try_exclusive(&path, operation)
}

fn try_exclusive(path: &str, operation: &str) -> Result<LifecycleGuard, Failure> {
    let storage = |e: std::io::Error| {
        Failure::new(
            Stage::Lock,
            Category::Storage,
            format!("cannot lock lifecycle state for {operation}: {e}"),
        )
    };
    let file = open_lock(Path::new(path), true).map_err(storage)?;
    fs4::FileExt::try_lock(&file).map_err(|e| match e {
        fs4::TryLockError::WouldBlock => Failure::new(
            Stage::Lock,
            Category::Busy,
            format!("另一个 creance 进程正在操作这个环境，请等待完成后再试（{path}）"),
        ),
        fs4::TryLockError::Error(e) => storage(e),
    })?;
    Ok(LifecycleGuard { file })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    #[test]
    fn a_lock_alias_never_truncates_an_existing_record() {
        let root = std::env::temp_dir().join(format!("creance-lock-alias-{}", creance_vm::token()));
        let state = root.join("state");
        fs::create_dir_all(&state).unwrap();
        let profile = root.to_str().unwrap();
        let lock = state.join("lifecycle.lock");
        let record = root.join("sentinel");
        for symlink in [false, true] {
            fs::write(&record, b"preserve these bytes").unwrap();
            if symlink {
                std::os::unix::fs::symlink(&record, &lock).unwrap();
            } else {
                fs::hard_link(&record, &lock).unwrap();
            }
            let was_idle = idle(profile);
            let result = acquire(profile, "setup");
            assert_eq!(fs::read(&record).unwrap(), b"preserve these bytes");
            assert!(result.is_err() && !was_idle);
            fs::remove_file(&lock).unwrap();
        }
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_dangling_or_non_file_lock_cannot_start_a_lifecycle_operation() {
        let root = std::env::temp_dir().join(format!("creance-lock-bad-{}", creance_vm::token()));
        let state = root.join("state");
        fs::create_dir_all(&state).unwrap();
        let profile = root.to_str().unwrap();
        let lock = state.join("lifecycle.lock");
        let missing = root.join("missing");
        std::os::unix::fs::symlink(&missing, &lock).unwrap();
        assert!(!idle(profile));
        let result = acquire(profile, "setup");
        assert!(!missing.exists(), "the lock created its link target");
        assert!(result.is_err());
        fs::remove_file(&lock).unwrap();
        fs::create_dir(&lock).unwrap();
        assert!(!idle(profile));
        assert!(acquire(profile, "setup").is_err());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn legacy_diagnostics_are_neither_authoritative_nor_rewritten() {
        let root = std::env::temp_dir().join(format!("creance-lock-old-{}", creance_vm::token()));
        let state = root.join("state");
        fs::create_dir_all(&state).unwrap();
        let profile = root.to_str().unwrap();
        let lock = state.join("lifecycle.lock");
        assert!(idle(profile) && !lock.exists());
        let bytes = b"pid=123 operation=up\n";
        fs::write(&lock, bytes).unwrap();
        let guard = acquire(profile, "stop").unwrap();
        assert!(!idle(profile));
        assert_eq!(fs::read(&lock).unwrap(), bytes);
        drop(guard);
        assert!(idle(profile));
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn second_open_file_description_cannot_take_held_lock() {
        let root = std::env::temp_dir().join(format!(
            "creance-lifecycle-test-{}-{}",
            std::process::id(),
            creance_vm::token()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let profile = root.to_string_lossy().into_owned();
        let first = acquire(&profile, "setup").unwrap();
        let err = acquire(&profile, "up").unwrap_err();
        assert!(err.contains("另一个 creance 进程"), "{err}");
        drop(first);
        acquire(&profile, "up").unwrap();
        std::fs::remove_dir_all(root).unwrap();
    }
}
