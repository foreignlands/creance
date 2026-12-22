//! An identity and its disk change together. Build away from the active
//! paths first. Only a fully prepared candidate can enter the journal.
//! Never delete a live instance, including on the error path.
use super::{CreationState, backup, config, creation, persona_dir, require_grant};
use crate::lifecycle::{Category, Failure, Stage, Target};
use creance_vm::{
    bundle::{Archive, Persona},
    guestprofile::{FILENAME, Profile},
    private, vm,
};
use std::fs;
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, MetadataExt};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::path::{Path, PathBuf};

use config::IDENTITY_JOURNAL as JOURNAL;
pub(crate) const BACKUPS: &str = "state/identity-backups";
pub(super) const PENDING: &str = "身份切换未完成或记录不可读。请保留整个环境及 state/identity-switch，核对 previous 和 next 后再恢复，勿直接删除记录。";
const CHANGED: &str = "环境在切换期间发生变化，已停止切换。请核对原环境。";
const STAMP: &str = "state/fingerprint.txt";
const SOURCES: &str = "proxy/sources.json";
pub(crate) const STALE: [&str; 5] = [
    "state/exit-evidence.json",
    "state/environment-ready",
    "state/operations.json",
    "state/security-check.json",
    "state/toolchain-missing",
];

fn failure(stage: Stage, category: Category) -> impl FnOnce(String) -> Failure {
    move |detail| Failure::new(stage, category, detail)
}

fn check_grant(target: &Target, cfg: &config::Config, action: &str) -> Result<(), Failure> {
    require_grant(&target.profile, cfg, action)
        .map_err(failure(Stage::Identity, Category::Approval))
}

pub(crate) fn require_settled(profile: &str) -> Result<(), String> {
    if config::identity_pending(Path::new(profile)) {
        Err(PENDING.into())
    } else {
        config::require_proxy_settled(Path::new(profile))
    }
}

pub(crate) fn directory(path: &Path) -> Result<(), String> {
    match fs::DirBuilder::new().mode(0o700).create(path) {
        Ok(()) => Ok(()),
        Err(e)
            if e.kind() == io::ErrorKind::AlreadyExists
                && path.symlink_metadata().is_ok_and(|m| m.is_dir()) =>
        {
            Ok(())
        }
        Err(e) => Err(format!("无法准备私有切换目录（{e}）")),
    }
}

// Compare records without reading a multi-GiB overlay into memory. Reject
// links, pipes and other unexpected objects, including broken links.
#[derive(PartialEq, Eq)]
pub(crate) struct Version {
    device: u64,
    inode: u64,
    len: u64,
    modified: (i64, i64),
}

impl From<fs::Metadata> for Version {
    fn from(m: fs::Metadata) -> Self {
        Self {
            device: m.dev(),
            inode: m.ino(),
            len: m.len(),
            modified: (m.mtime(), m.mtime_nsec()),
        }
    }
}

pub(crate) fn version(path: &Path, dir: bool) -> Result<Option<Version>, String> {
    match path.symlink_metadata() {
        Ok(m) if (dir && m.is_dir()) || (!dir && m.is_file()) => Ok(Some(m.into())),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        _ => Err("切换对象异常或无法读取，已停止操作。".into()),
    }
}

#[derive(Default)]
pub(crate) struct Moves(Vec<(PathBuf, PathBuf, fs::File, Version)>);

impl Moves {
    pub(crate) fn transfer(&mut self, from: &Path, to: &Path) -> Result<(), Failure> {
        // Keep the original inode open until commit or rollback, so a later
        // writer cannot reuse the inode number and be mistaken for our file.
        let storage = |e: io::Error| Failure::new(Stage::Publish, Category::Storage, e.to_string());
        let entry = from.symlink_metadata().map_err(storage)?;
        if !entry.is_file() && !entry.is_dir() {
            return Err(Failure::new(Stage::Publish, Category::Conflict, CHANGED));
        }
        let held = fs::File::open(from).map_err(storage)?;
        let expected = Version::from(entry);
        if Version::from(held.metadata().map_err(storage)?) != expected {
            return Err(Failure::new(Stage::Publish, Category::Conflict, CHANGED));
        }
        let record = (from.to_owned(), to.to_owned(), held, expected);
        self.0.reserve(1);
        private::move_new(from, to).map_err(|e| {
            let category = if e.kind() == io::ErrorKind::AlreadyExists {
                Category::Conflict
            } else {
                Category::Storage
            };
            Failure::new(
                Stage::Publish,
                category,
                format!("无法独占移动切换对象（{e}）"),
            )
        })?;
        self.0.push(record);
        Ok(())
    }

    fn commit(&mut self) {
        self.0.clear();
    }

    fn rollback(&mut self) -> Result<(), String> {
        let mut complete = true;
        for (original, current, _held, expected) in self.0.drain(..).rev() {
            if !current
                .symlink_metadata()
                .is_ok_and(|m| Version::from(m) == expected)
                || private::move_new(&current, &original).is_err()
            {
                complete = false;
            }
        }
        if complete {
            Ok(())
        } else {
            Err(PENDING.into())
        }
    }
}

impl Drop for Moves {
    fn drop(&mut self) {
        // Unwind before the caller releases the store and lifecycle locks.
        // A conflicting writer leaves the journal in place for recovery.
        let _ = self.rollback();
    }
}

pub(crate) fn publish_candidate(
    journal: &Path,
    history: &Path,
    destination: &Path,
    publish: impl FnOnce(&mut Moves) -> Result<(), Failure>,
    check_history: impl Fn() -> Result<(), Failure>,
    can_archive: impl FnOnce() -> bool,
) -> Result<(), Failure> {
    let mut moves = Moves::default();
    // Keep the undo log outside the unwind boundary: an interrupted publish
    // must pass the same rollback and archival checks as a returned error.
    let result = catch_unwind(AssertUnwindSafe(|| {
        publish(&mut moves)?;
        check_history()?;
        private::move_new(journal, destination).map_err(|e| {
            Failure::new(
                Stage::Publish,
                Category::Storage,
                format!("无法归档原身份（{e}）"),
            )
        })?;
        Ok::<(), Failure>(())
    }))
    .unwrap_or_else(|_| {
        Err(Failure::new(
            Stage::Publish,
            Category::Internal,
            "身份发布异常中断。",
        ))
    });
    if let Err(error) = result {
        let pending = || Failure::new(Stage::Rollback, Category::Recovery, PENDING);
        moves.rollback().map_err(|_| pending())?;
        // A failed Lima create may already own a new instance. Its
        // directory must never be mistaken for the previous identity.
        if !can_archive() {
            return Err(pending());
        }
        check_history().map_err(|_| pending())?;
        let failed = history.join(format!("failed-{}", creance_vm::token()));
        private::move_new(journal, &failed).map_err(|_| pending())?;
        return Err(error.with_context(format!(
            "原身份已保留。未启用的候选资料保存在 {}。",
            failed.display()
        )));
    }
    moves.commit();
    Ok(())
}

struct Switch<'a> {
    target: &'a Target,
    state: CreationState,
    config_name: String,
    action: String,
    before: Persona,
    after: Persona,
}

impl Switch<'_> {
    fn live(&self) -> &Path {
        Path::new(&self.target.profile)
    }

    fn validate_current(&self) -> Result<(), Failure> {
        let t = self.target;
        let cfg = config::load(&t.config_path)
            .map_err(failure(Stage::Validate, Category::Configuration))?;
        if self.before
            != Archive::capture(self.live(), &self.config_name, false, true)
                .map_err(failure(Stage::Identity, Category::Storage))?
                .current
            || vm::environment_dir(&t.profile) != t.workspace
            || vm::instance_name(&t.profile, &t.workspace) != t.instance
            || creation::inspect(&t.profile, &t.instance, Some(&cfg)).ok() != Some(self.state)
            || (self.state == CreationState::Created
                && !vm::instance_stopped(&t.profile, &t.instance))
        {
            return Err(Failure::new(Stage::Identity, Category::Conflict, CHANGED));
        }
        check_grant(t, &cfg, &self.action)
    }

    fn records(&self) -> Vec<PathBuf> {
        let mut paths = vec![PathBuf::from(STAMP), PathBuf::from("state/setup-progress")];
        paths.extend(STALE.map(PathBuf::from));
        paths.push(self.config_name.clone().into());
        paths.push(FILENAME.into());
        if self.after.sources.is_some() {
            paths.push(SOURCES.into());
        }
        paths
    }

    // This is the exact set permitted to change. Check again after the
    // expensive image build, including the backing file and the old disk.
    fn versions(&self) -> Result<Vec<Option<Version>>, String> {
        let mut files = self.records();
        #[cfg(target_os = "linux")]
        if self.state == CreationState::Created {
            let old = Path::new("state/qemu").join(&self.target.instance);
            files.extend([
                old.join("instance.json"),
                old.join("disk.qcow2"),
                self.base(),
            ]);
        }
        files.extend([
            PathBuf::from("environment.json"),
            PathBuf::from("workbench.json"),
        ]);
        files
            .iter()
            .map(|p| version(&self.live().join(p), false))
            .collect()
    }

    #[cfg(target_os = "linux")]
    fn base(&self) -> PathBuf {
        use creance_vm::qemu::{ARCH, image};
        image::base_image_path(&vm::state_dir(&self.target.profile), ARCH).into()
    }

    fn verify(&self, root: &Path, cfg: &config::Config) -> Result<(), String> {
        backup::verify(root, &self.config_name, &self.after)?;
        if fs::read(root.join(STAMP)).ok().as_deref() != Some(cfg.guest_fingerprint().as_bytes()) {
            return Err("切换后的创建记录回读不一致。".into());
        }
        #[cfg(target_os = "linux")]
        {
            let dir = root.join("state/qemu").join(&self.target.instance);
            for name in [
                "instance.json",
                "disk.qcow2",
                "seed.img",
                "id_ed25519",
                "hw.json",
            ] {
                if !version(&dir.join(name), false)?.is_some_and(|v| v.len > 0) {
                    return Err("新实例缺少有效磁盘或必要文件。".into());
                }
            }
            let profile = root.to_str().ok_or("实例路径无效")?;
            let record = creance_vm::qemu::load_instance(profile, &self.target.instance)?;
            if record.name != self.target.instance
                || record.workspace != self.target.workspace
                || !vm::instance_stopped(profile, &self.target.instance)
            {
                return Err("无法核实新实例及其工作区。".into());
            }
        }
        Ok(())
    }

    fn stage(
        &self,
        stage: &Path,
        cfg: &config::Config,
        options: &vm::SetupOptions,
    ) -> Result<(), Failure> {
        let next = stage.join("next");
        let previous = stage.join("previous");
        for root in [&previous, &next] {
            directory(root).map_err(failure(Stage::Identity, Category::Storage))?;
            directory(&root.join("state")).map_err(failure(Stage::Identity, Category::Storage))?;
        }
        for (path, value) in [
            (self.config_name.as_str(), &self.after.config),
            (FILENAME, &self.after.guest),
            (SOURCES, &self.after.sources),
        ] {
            if let Some(text) = value {
                let path = next.join(path);
                let parent = path.parent().ok_or_else(|| {
                    Failure::new(Stage::Identity, Category::Configuration, "切换路径无效")
                })?;
                directory(parent).map_err(failure(Stage::Identity, Category::Storage))?;
                private::write_new_file(&path, text.as_bytes())
                    .map_err(failure(Stage::Identity, Category::Storage))?;
            }
        }
        #[cfg(target_os = "linux")]
        {
            directory(&previous.join("state/qemu"))
                .map_err(failure(Stage::Identity, Category::Storage))?;
            let t = self.target;
            if creance_vm::qemu::setup_with_images(
                next.to_str().ok_or_else(|| {
                    Failure::new(Stage::CreateDisk, Category::Storage, "暂存路径无效")
                })?,
                &t.instance,
                options,
                &t.profile,
                self.state == CreationState::Created,
            )
            .map_err(failure(Stage::CreateDisk, Category::Backend))?
                != 0
            {
                return Err(Failure::new(
                    Stage::CreateDisk,
                    Category::Backend,
                    "新实例准备失败。",
                ));
            }
        }
        #[cfg(target_os = "macos")]
        let _ = options;
        private::write_new_file(&next.join(STAMP), cfg.guest_fingerprint().as_bytes())
            .map_err(failure(Stage::Finalize, Category::Storage))?;
        creance_vm::write_private_atomic(
            next.join("state/setup-progress")
                .to_str()
                .ok_or_else(|| Failure::new(Stage::Finalize, Category::Storage, "暂存路径无效"))?,
            b"done",
        )
        .map_err(failure(Stage::Finalize, Category::Storage))?;
        self.verify(&next, cfg)
            .map_err(failure(Stage::Finalize, Category::Storage))?;
        #[cfg(target_os = "linux")]
        {
            let disk = next
                .join("state/qemu")
                .join(&self.target.instance)
                .join("disk.qcow2");
            if disk
                .symlink_metadata()
                .map_err(|e| Failure::new(Stage::CreateDisk, Category::Storage, e.to_string()))?
                .nlink()
                != 1
            {
                return Err(Failure::new(
                    Stage::CreateDisk,
                    Category::Conflict,
                    "新磁盘不是独立文件，拒绝切换。",
                ));
            }
            creance_vm::qemu::image::verify_overlay(&disk, &self.base(), options.disk_gib)
                .map_err(failure(Stage::CreateDisk, Category::Backend))?;
        }
        Ok(())
    }

    fn publish(
        &self,
        moves: &mut Moves,
        journal: &Path,
        cfg: &config::Config,
        versions: &[Option<Version>],
    ) -> Result<(), Failure> {
        let live = self.live();
        let next = journal.join("next");
        let previous = journal.join("previous");
        let paths = self.records();
        // Withdraw the completion stamp before moving an identity. Publish
        // the replacement stamp last, after all matching files are visible.
        for (path, expected) in paths.iter().zip(versions) {
            if &version(&live.join(path), false)
                .map_err(failure(Stage::Publish, Category::Storage))?
                != expected
            {
                return Err(Failure::new(Stage::Publish, Category::Conflict, CHANGED));
            }
            if expected.is_some() {
                moves.transfer(&live.join(path), &previous.join(path))?;
            }
        }
        #[cfg(target_os = "linux")]
        {
            let dir = Path::new("state/qemu").join(&self.target.instance);
            if self.state == CreationState::Created {
                if !vm::instance_stopped(&self.target.profile, &self.target.instance) {
                    return Err(Failure::new(Stage::Publish, Category::Conflict, CHANGED));
                }
                moves.transfer(&live.join(&dir), &previous.join(&dir))?;
            }
            moves.transfer(&next.join(&dir), &live.join(&dir))?;
        }
        for path in paths.iter().rev() {
            if !STALE.iter().any(|name| path == Path::new(name)) {
                moves.transfer(&next.join(path), &live.join(path))?;
            }
        }
        self.verify(live, cfg)
            .map_err(failure(Stage::Publish, Category::Storage))?;
        if creation::inspect(&self.target.profile, &self.target.instance, Some(cfg)).ok()
            != Some(CreationState::Created)
            || STALE
                .iter()
                .any(|p| !matches!(version(&live.join(p), false), Ok(None)))
        {
            return Err(Failure::new(Stage::Publish, Category::Conflict, CHANGED));
        }
        Ok(())
    }

    fn run(&self, memory: u32, cpus: u32) -> Result<(), Failure> {
        let live = self.live();
        let t = self.target;
        let invalid =
            |message: &str| Failure::new(Stage::Identity, Category::Configuration, message);
        let cfg = config::decode(
            self.after
                .config
                .as_deref()
                .ok_or_else(|| invalid("缺少配置"))?
                .as_bytes(),
        )
        .map_err(failure(Stage::Identity, Category::Configuration))?;
        let guest: Profile = serde_json::from_str(
            self.after
                .guest
                .as_deref()
                .ok_or_else(|| invalid("缺少来宾身份"))?,
        )
        .map_err(|_| invalid("来宾身份无效"))?;
        guest
            .validate()
            .map_err(failure(Stage::Identity, Category::Configuration))?;
        let options = t.options(memory, cpus, &cfg, guest);
        self.validate_current()?;
        #[cfg(target_os = "linux")]
        {
            directory(&live.join("state/qemu"))
                .map_err(failure(Stage::CreateDisk, Category::Storage))?;
            directory(&live.join("state/images"))
                .map_err(failure(Stage::CreateDisk, Category::Storage))?;
            if self.state == CreationState::Created {
                if !version(&self.base(), false)
                    .map_err(failure(Stage::Validate, Category::Storage))?
                    .is_some_and(|v| v.len > 0)
                {
                    return Err(Failure::new(
                        Stage::Validate,
                        Category::Recovery,
                        "原基础镜像缺失，已保留旧盘，请找回原镜像。",
                    ));
                }
                let disk = live.join("state/qemu").join(&t.instance).join("disk.qcow2");
                creance_vm::qemu::image::verify_backing(&disk, &self.base())
                    .map_err(failure(Stage::Validate, Category::Backend))?;
            }
        }
        let workspace_error =
            |message: &str| Failure::new(Stage::Workspace, Category::Storage, message);
        if self.state == CreationState::Created && !Path::new(&t.workspace).is_dir() {
            return Err(workspace_error("原工作区不可用，已停止切换。"));
        }
        fs::create_dir_all(&t.workspace)
            .map_err(|_| workspace_error("无法准备工作区，未切换身份"))?;
        let workspace =
            fs::canonicalize(&t.workspace).map_err(|_| workspace_error("无法核对工作区"))?;
        let state = fs::canonicalize(live.join("state"))
            .map_err(|_| workspace_error("无法核对环境目录"))?;
        if workspace.starts_with(&state) || state.starts_with(&workspace) {
            return Err(Failure::new(
                Stage::Workspace,
                Category::Conflict,
                "工作区与私有环境目录重叠，拒绝切换。",
            ));
        }
        let journal = live.join(JOURNAL);
        let history = live.join(BACKUPS);
        directory(&history).map_err(failure(Stage::Publish, Category::Storage))?;
        let versions = self
            .versions()
            .map_err(failure(Stage::Validate, Category::Storage))?;
        let changed = || Failure::new(Stage::Publish, Category::Conflict, CHANGED);
        let history_id = version(&history, true)
            .map_err(failure(Stage::Publish, Category::Storage))?
            .ok_or_else(changed)?;
        let check_history = || {
            if version(&history, true)
                .map_err(failure(Stage::Publish, Category::Storage))?
                .as_ref()
                == Some(&history_id)
            {
                Ok(())
            } else {
                Err(changed())
            }
        };
        let recheck = || {
            self.validate_current()?;
            if self
                .versions()
                .map_err(failure(Stage::Validate, Category::Storage))?
                != versions
            {
                return Err(changed());
            }
            Ok(())
        };
        let destination = history.join(creance_vm::token());
        // The private directory helper accepts string errors. Preserve the
        // original typed failure separately from its own filesystem errors.
        let mut cause = None;
        private::publish_new_dir(&journal, |stage| {
            self.stage(stage, &cfg, &options)
                .and_then(|()| check_history())
                .and_then(|()| recheck())
                .map_err(|error| {
                    cause = Some(error);
                    "身份切换准备中止。".to_owned()
                })
        })
        .map_err(|e| cause.unwrap_or_else(|| Failure::new(Stage::Publish, Category::Storage, e)))?;

        publish_candidate(
            &journal,
            &history,
            &destination,
            |moves| {
                recheck()?;
                // Lima owns its instance layout. Only a proven-empty profile can
                // reach this call. Never relocate or delete an existing Lima VM.
                #[cfg(target_os = "macos")]
                if vm::setup_instance(&t.profile, &t.instance, &options) != 0 {
                    return Err(Failure::new(
                        Stage::CreateDisk,
                        Category::Backend,
                        "Lima 创建失败，已保留现场。",
                    ));
                }
                self.publish(moves, &journal, &cfg, &versions)
            },
            check_history,
            || {
                #[cfg(target_os = "macos")]
                {
                    creation::inspect(&t.profile, &t.instance, None).ok()
                        == Some(CreationState::Empty)
                }
                #[cfg(not(target_os = "macos"))]
                {
                    true
                }
            },
        )?;
        let _ = private::record_owner(&t.profile);
        // A closed stdout cannot turn a committed switch into a failed one.
        let _ = writeln!(
            io::stdout().lock(),
            "身份已切换。原资料保存在 {}。新实例尚未启动，请使用 creance up。",
            destination.display()
        );
        Ok(())
    }
}

pub(super) fn change(
    target: &Target,
    name: Option<&str>,
    memory: u32,
    cpus: u32,
) -> Result<(), Failure> {
    let profile = &target.profile;
    if !Path::new(profile).is_absolute() {
        return Err(Failure::new(
            Stage::Validate,
            Category::Configuration,
            "身份切换需要绝对配置路径，以便旧盘和新盘始终指向同一基础镜像。",
        ));
    }
    let state = target.identity_state()?;
    let dir = name
        .map(|name| persona_dir(profile, name))
        .transpose()
        .map_err(failure(Stage::Identity, Category::Configuration))?;
    let action = name
        .map(|s| format!("persona-use-{s}"))
        .unwrap_or_else(|| "identity-reset".into());
    let config_name = backup::config_name(&target.config_path)
        .map_err(failure(Stage::Validate, Category::Configuration))?;
    let cfg = config::load(&target.config_path)
        .map_err(failure(Stage::Validate, Category::Configuration))?;
    check_grant(target, &cfg, &action)?;

    // The target already owns the lifecycle permit. Acquire the store lock
    // second and keep its own I/O failure separate from the switch result.
    let locked = || -> Result<(), Failure> {
        let before = Archive::capture(Path::new(profile), &config_name, false, true)
            .map_err(failure(Stage::Identity, Category::Storage))?
            .current;
        if Profile::load(profile)
            .map_err(failure(Stage::Identity, Category::Configuration))?
            .is_none()
            && state == CreationState::Created
        {
            return Err(Failure::new(
                Stage::Identity,
                Category::Recovery,
                "当前来宾身份缺失，已保留实例。请先找回原身份。",
            ));
        }
        let after =
            match dir {
                Some(dir) => backup::selected_persona(profile, &dir, &before)
                    .map_err(failure(Stage::Identity, Category::Conflict))?,
                None => Persona {
                    config: before.config.clone(),
                    guest: Some(serde_json::to_string_pretty(&Profile::generate()).map_err(
                        |e| Failure::new(Stage::Identity, Category::Internal, e.to_string()),
                    )?),
                    ..Persona::default()
                },
            };
        #[cfg(target_os = "macos")]
        if state == CreationState::Created {
            return Err(Failure::new(
                Stage::Identity,
                Category::Conflict,
                "当前版本无法安全保留并替换已有 Lima 实例。已保留原盘及身份，请在独立的新环境恢复身份资料。",
            ));
        }
        Switch {
            target,
            state,
            config_name,
            action,
            before,
            after,
        }
        .run(memory, cpus)
    };
    creance_proxy::with_store_lock(profile, || Ok(locked()))
        .map_err(failure(Stage::Lock, Category::Storage))?
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn publication_panic_archives_only_a_complete_rollback() {
        for conflict in [false, true] {
            let root = std::env::temp_dir().join(format!("switch-panic-{}", creance_vm::token()));
            let journal = root.join(JOURNAL);
            let history = root.join(BACKUPS);
            fs::create_dir_all(journal.join("previous")).unwrap();
            fs::create_dir(&history).unwrap();
            let original = root.join("guest");
            let previous = journal.join("previous/guest");
            fs::write(&original, "before").unwrap();
            let failure = publish_candidate(
                &journal,
                &history,
                &history.join("success"),
                |moves| {
                    moves.transfer(&original, &previous)?;
                    if conflict {
                        fs::write(&original, "late").unwrap();
                    }
                    panic!("interrupted publication");
                },
                || Ok(()),
                || true,
            )
            .unwrap_err()
            .public();
            assert_eq!(journal.exists(), conflict);
            if conflict {
                assert_eq!(failure.stage, Stage::Rollback);
                assert_eq!(failure.category, Category::Recovery);
                assert_eq!(fs::read(&original).unwrap(), b"late");
                assert_eq!(fs::read(previous).unwrap(), b"before");
            } else {
                assert_eq!(failure.stage, Stage::Publish);
                assert_eq!(failure.category, Category::Internal);
                assert_eq!(fs::read(&original).unwrap(), b"before");
                assert!(
                    fs::read_dir(history)
                        .unwrap()
                        .next()
                        .unwrap()
                        .unwrap()
                        .file_name()
                        .to_string_lossy()
                        .starts_with("failed-")
                );
            }
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn a14_unwind_restores_the_original_before_releasing_the_transaction() {
        let root = std::env::temp_dir().join(format!("switch-unwind-{}", creance_vm::token()));
        fs::create_dir(&root).unwrap();
        let original = root.join("original");
        let journal = root.join("journal");
        fs::write(&original, b"original disk").unwrap();
        let outcome = std::panic::catch_unwind(|| {
            let mut moves = Moves::default();
            moves.transfer(&original, &journal).unwrap();
            panic!("late publication failure");
        });
        assert!(outcome.is_err());
        assert_eq!(fs::read(&original).unwrap(), b"original disk");
        assert!(!journal.exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unwind_respects_commit_and_will_not_overwrite_a_late_writer() {
        for commit in [false, true] {
            let root = std::env::temp_dir().join(format!("switch-commit-{}", creance_vm::token()));
            fs::create_dir(&root).unwrap();
            let original = root.join("original");
            let backup = root.join("backup");
            fs::write(&original, b"saved").unwrap();
            let outcome = std::panic::catch_unwind(|| {
                let mut moves = Moves::default();
                moves.transfer(&original, &backup).unwrap();
                if commit {
                    moves.commit();
                } else {
                    fs::write(&original, b"late writer").unwrap();
                }
                panic!("interrupted");
            });
            assert!(outcome.is_err());
            assert_eq!(fs::read(&backup).unwrap(), b"saved");
            if commit {
                assert!(!original.exists());
            } else {
                assert_eq!(fs::read(&original).unwrap(), b"late writer");
            }
            fs::remove_dir_all(root).unwrap();
        }
    }

    #[test]
    fn rollback_does_not_hide_a_concurrent_edit_to_a_published_file() {
        let root = std::env::temp_dir().join(format!("switch-edit-{}", creance_vm::token()));
        fs::create_dir(&root).unwrap();
        let mut moves = Moves::default();
        let source = root.join("stage");
        let target = root.join("live");
        fs::write(&source, "our bytes").unwrap();
        moves.transfer(&source, &target).unwrap();
        fs::write(&target, "edited in place").unwrap();
        assert!(moves.rollback().is_err());
        assert_eq!(fs::read(target).unwrap(), b"edited in place");
        fs::remove_dir_all(root).unwrap();
    }

    // Simulate a late stamp collision after moving the original directory,
    // credentials, and exposing a new library. Rollback must not clobber an
    // intervening writer, even when that leaves the journal for inspection.
    #[test]
    fn publication_failure_reverses_disk_files_and_new_library_in_reverse_order() {
        for race in [false, true] {
            let root = std::env::temp_dir().join(format!("switch-journal-{}", creance_vm::token()));
            let journal = root.join("state/identity-switch");
            let old = journal.join("previous");
            let new = journal.join("next");
            fs::create_dir_all(&old).unwrap();
            fs::create_dir_all(new.join("vm")).unwrap();
            fs::create_dir(root.join("vm")).unwrap();
            fs::write(root.join("vm/disk"), "old").unwrap();
            fs::write(new.join("vm/disk"), "new").unwrap();
            fs::write(root.join("guest"), "before").unwrap();
            fs::write(new.join("guest"), "after").unwrap();
            fs::write(new.join("sources"), "new sources").unwrap();
            fs::write(new.join("stamp"), "new stamp").unwrap();
            let mut moves = Moves::default();
            for name in ["vm", "guest"] {
                moves.transfer(&root.join(name), &old.join(name)).unwrap();
                moves.transfer(&new.join(name), &root.join(name)).unwrap();
            }
            moves
                .transfer(&new.join("sources"), &root.join("sources"))
                .unwrap();
            fs::write(root.join("stamp"), "late").unwrap();
            assert!(
                moves
                    .transfer(&new.join("stamp"), &root.join("stamp"))
                    .is_err()
            );
            if race {
                fs::rename(root.join("guest"), root.join("displaced")).unwrap();
                fs::write(root.join("guest"), "unrelated").unwrap();
            }
            assert_eq!(moves.rollback().is_ok(), !race);
            assert_eq!(fs::read(root.join("vm/disk")).unwrap(), b"old");
            assert_eq!(fs::read(new.join("vm/disk")).unwrap(), b"new");
            assert_eq!(fs::read(root.join("stamp")).unwrap(), b"late");
            assert!(!root.join("sources").exists());
            if race {
                assert_eq!(fs::read(root.join("guest")).unwrap(), b"unrelated");
                assert_eq!(fs::read(old.join("guest")).unwrap(), b"before");
            } else {
                assert_eq!(fs::read(root.join("guest")).unwrap(), b"before");
            }
            fs::remove_dir_all(root).unwrap();
        }
    }
}
