//! One profile owns one persistent environment. Only proven absence grants
//! permission to create. The status page is advisory; the writer checks
//! again while holding the cross-process lifecycle lock.

use crate::lifecycle::Target;
use crate::lifecycle::{Category, Environment, Failure, Stage};
use creance_vm::{config, vm};
use std::fs;
use std::io;
use std::path::Path;

pub(crate) const RECOVERY: &str = "无法确认环境记录与磁盘一致，已保留原有数据。请核对环境目录和配置，先备份虚拟机磁盘和工作区，再重新检查。";
const EXISTING: &str =
    "已有环境已保留。普通 setup 不再重建磁盘，请用 creance up 继续，或在工作台重新检查。";
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum CreationState {
    Empty,
    Created,
    Recovery,
}

fn metadata(path: &Path) -> io::Result<Option<fs::Metadata>> {
    match fs::symlink_metadata(path) {
        Ok(m) => Ok(Some(m)),
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

// A dangling link, FIFO or unreadable file must never count as absence.
fn record(path: &Path) -> io::Result<Option<String>> {
    match metadata(path)? {
        None => Ok(None),
        Some(m) if m.is_file() => fs::read_to_string(path).map(Some),
        _ => Err(io::Error::other("invalid record")),
    }
}

pub(super) fn inspect(
    profile: &str,
    instance: &str,
    cfg: Option<&config::Config>,
) -> io::Result<CreationState> {
    use CreationState::*;
    let state = vm::state_dir(profile);
    let state = Path::new(&state);
    // Restoring a profile on the other platform must not silently start a
    // second environment with the same identity and new completion records.
    let other = state.join(if cfg!(target_os = "macos") {
        "qemu"
    } else {
        "lima"
    });
    if let Some(home) = metadata(&other)?
        && (!home.is_dir() || fs::read_dir(&other)?.next().is_some())
    {
        return Ok(Recovery);
    }
    let stamp = record(&state.join("fingerprint.txt"))?;
    let ready = record(&state.join("environment-ready"))?;
    let workspace = vm::environment_dir(profile);
    // environment_dir can fall back to a new path on a damaged record.
    // This fallback alone must not authorize creating a different target.
    if let Some(saved) = record(&Path::new(profile).join("environment.json"))? {
        let saved: serde_json::Value = serde_json::from_str(&saved)?;
        if saved["directory"].as_str() != Some(&workspace) || !Path::new(&workspace).is_absolute() {
            return Ok(Recovery);
        }
    }
    let root = vm::instances_root(profile);
    let root = Path::new(&root);
    let mut found = false;
    if let Some(home) = metadata(root)? {
        #[cfg(target_os = "linux")]
        if !home.is_dir() {
            return Ok(Recovery);
        }
        #[cfg(target_os = "macos")]
        if !home.is_symlink() || root.canonicalize()? != state.join("lima").canonicalize()? {
            return Ok(Recovery);
        }
        for entry in fs::read_dir(root)? {
            let entry = entry?;
            let name = entry.file_name();
            // Lima also keeps its own keys, caches and network data here.
            #[cfg(target_os = "macos")]
            if matches!(
                name.to_str(),
                Some("_config" | "_networks" | "_disks" | "_cache")
            ) {
                continue;
            }
            if name != instance || !entry.file_type()?.is_dir() {
                return Ok(Recovery);
            }
            found = true;
        }
    }
    if !found {
        return Ok(if stamp.is_none() && ready.is_none() {
            Empty
        } else {
            Recovery
        });
    }
    let (Some(stamp), Some(cfg)) = (stamp, cfg) else {
        return Ok(Recovery);
    };
    // A disk belongs to the guest provisioned with it. Re-generating a
    // missing identity at boot would silently detach the stored credentials.
    let guest = Path::new(profile).join(creance_vm::guestprofile::FILENAME);
    if !metadata(&guest)?.is_some_and(|m| m.is_file())
        || !matches!(
            creance_vm::guestprofile::Profile::load(profile),
            Ok(Some(_))
        )
        || stamp.trim() != cfg.guest_fingerprint()
    {
        return Ok(Recovery);
    }
    let marker = vm::instance_marker(profile, instance);
    if !metadata(Path::new(&marker))?.is_some_and(|m| m.is_file() && m.len() > 0) {
        return Ok(Recovery);
    }
    #[cfg(target_os = "linux")]
    {
        let disk = root.join(instance).join("disk.qcow2");
        let Ok(inst) = creance_vm::qemu::load_instance(profile, instance) else {
            return Ok(Recovery);
        };
        if inst.name != instance
            || inst.workspace != workspace
            || !metadata(&disk)?.is_some_and(|m| m.is_file() && m.len() > 0)
        {
            return Ok(Recovery);
        }
        fs::File::open(disk)?;
    }
    #[cfg(target_os = "macos")]
    fs::File::open(marker)?;
    Ok(Created)
}

pub(crate) fn creation_state(
    profile: &str,
    instance: &str,
    cfg: Option<&config::Config>,
) -> CreationState {
    if super::switch::require_settled(profile).is_err() {
        return CreationState::Recovery;
    }
    inspect(profile, instance, cfg).unwrap_or(CreationState::Recovery)
}

impl Target {
    fn checked_state(&self) -> Result<CreationState, Failure> {
        let cfg = config::load(&self.config_path);
        let state = creation_state(&self.profile, &self.instance, cfg.as_ref().ok());
        if state == CreationState::Recovery {
            return Err(Failure::new(Stage::Validate, Category::Recovery, RECOVERY));
        }
        if cfg.is_err() {
            return Err(Failure::new(
                Stage::Validate,
                Category::Configuration,
                "无法读取环境配置。请在工作台检查配置，新环境请先运行 creance init。",
            ));
        }
        Ok(state)
    }

    pub(super) fn check_create(&self) -> Result<(), Failure> {
        if self.checked_state()? != CreationState::Empty {
            return Err(Failure::new(Stage::Validate, Category::Conflict, EXISTING));
        }
        Ok(())
    }

    // Applying a specification also requires a proven empty target.
    pub(super) fn for_apply(env: &Environment) -> Result<Self, Failure> {
        let target = env.writer("apply")?;
        target.check_create()?;
        Ok(target)
    }

    pub(super) fn identity_state(&self) -> Result<CreationState, Failure> {
        let state = self.checked_state()?;
        if state == CreationState::Created && !vm::instance_stopped(&self.profile, &self.instance) {
            return Err(Failure::new(
                Stage::Identity,
                Category::Conflict,
                "无法确认实例已停止，请检查环境，先执行 creance stop 再更换身份。",
            ));
        }
        Ok(state)
    }

    pub(super) fn still_empty(&self) -> bool {
        vm::environment_dir(&self.profile) == self.workspace
            && vm::instance_name(&self.profile, &self.workspace) == self.instance
            && creation_state(&self.profile, &self.instance, None) == CreationState::Empty
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn worker_holds_the_permit_and_never_overwrites_late_evidence() {
        let root = std::env::temp_dir().join(format!("creance-permit-{}", creance_vm::token()));
        fs::create_dir(&root).unwrap();
        let config_path = root.join("config.json");
        config::write_private_config(config_path.to_str().unwrap(), &config::default_config())
            .unwrap();
        fs::write(
            root.join("environment.json"),
            serde_json::json!({"directory":root.join("workspace")}).to_string(),
        )
        .unwrap();
        let profile = root.to_str().unwrap();
        let env = Environment::from_config(config_path.to_str().unwrap());
        let prepare = || Target::for_apply(&env).unwrap();
        let stamp = root.join("state/fingerprint.txt");

        // A non-cooperating writer appeared between acceptance and execution.
        let target = prepare();
        fs::write(&stamp, "late").unwrap();
        let failure = target
            .provision(8, 4, |_, _, _| panic!("unexpected create"))
            .unwrap_err();
        assert_eq!(failure.public().category, Category::Recovery);
        assert_eq!(fs::read(&stamp).unwrap(), b"late");
        assert!(!root.join("state/setup-progress").exists());
        assert!(!root.join("workspace").exists());

        // Even a record arriving during the backend operation is not replaced.
        fs::remove_file(&stamp).unwrap();
        let target = prepare();
        let code = std::thread::spawn(move || {
            target.provision(8, 4, |profile, _, _| {
                assert!(crate::lifecycle::acquire(profile, "competing").is_err());
                fs::write(
                    Path::new(profile).join("state/fingerprint.txt"),
                    "concurrent",
                )
                .unwrap();
                0
            })
        })
        .join()
        .unwrap();
        assert_eq!(code.unwrap_err().public().stage, Stage::Finalize);
        assert_eq!(fs::read(&stamp).unwrap(), b"concurrent");
        assert!(crate::lifecycle::idle(profile));
        fs::remove_dir_all(root).unwrap();
    }
}
