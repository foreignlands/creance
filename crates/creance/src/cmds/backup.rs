//! Assemble the portable, allowlisted part of a profile here, above both VM
//! and proxy. Restoring a store never means the network has been verified.
use super::*;
use creance_vm::{
    bundle::{Archive, Persona},
    guestprofile::Profile,
    private,
};
use std::fs;

pub(super) fn config_name(config_path: &str) -> Result<String, String> {
    Path::new(config_path)
        .file_name()
        .and_then(|s| s.to_str())
        .map(str::to_owned)
        .ok_or_else(|| "配置文件名无效".to_owned())
}

fn encode(value: &impl serde::Serialize) -> Result<String, String> {
    serde_json::to_string_pretty(value).map_err(|_| "无法序列化身份资料".into())
}

// Only transient local credentials change. Do not resolve keychain references
// or remove configured approval requirements, even if a store was omitted.
fn portable(p: &mut Persona) -> Result<(), String> {
    if let Some(text) = &mut p.guest {
        let mut guest: Profile = serde_json::from_str(text).map_err(|_| "身份文件格式无效")?;
        guest.validate()?;
        guest.session_token = creance_vm::token();
        *text = encode(&guest)?;
    }
    let original_store = p
        .sources
        .as_deref()
        .map(|text| creance_proxy::decode_store(text.as_bytes()))
        .transpose()?;
    if let Some(text) = &mut p.config {
        let mut cfg = config::decode(text.as_bytes()).map_err(|_| "环境配置无效，请检查源配置")?;
        // A manual proxy can also use the username "session". Only detach
        // an endpoint associated with this store or a managed revision.
        if original_store
            .as_ref()
            .is_some_and(|store| store.endpoint() == cfg.proxy_url)
            || (!cfg.proxy_revision.is_empty()
                && cfg.proxy_url.starts_with("socks5://session:")
                && cfg.proxy_url.contains("@127.0.0.1:"))
        {
            cfg.proxy_url = config::default_config().proxy_url;
        }
        cfg.proxy_revision.clear();
        *text = encode(&cfg)?;
    }
    if let Some(store) = original_store {
        p.sources = Some(encode(&store.for_restore()?)?);
    }
    Ok(())
}

fn prepare(archive: &mut Archive) -> Result<(), String> {
    portable(&mut archive.current)?;
    for p in archive.saved.values_mut() {
        portable(p)?;
    }
    Ok(())
}

fn describe(label: &str, p: &Persona) {
    let status = |present| if present { "包含" } else { "缺失" };
    println!(
        "{label}  config.json [{}]  guest-profile.json [{}]  proxy/sources.json [{}]",
        status(p.config.is_some()),
        status(p.guest.is_some()),
        if p.sources_omitted {
            "未选择，导出时可加 --include-sources"
        } else {
            status(p.sources.is_some())
        }
    );
    if let Some(text) = &p.config
        && let Ok(cfg) = config::decode(text.as_bytes())
    {
        if !cfg.approval_bot_token.is_empty() {
            println!("  含审批设置，请在目标机重新核实授权。");
        }
        if creance_vm::secret::is_reference(&cfg.approval_bot_token)
            || creance_vm::secret::is_reference(&cfg.proxy_url)
        {
            println!("  只含钥匙串引用，需要在目标机重新配置。");
        }
    }
    if let Some(text) = &p.sources
        && let Ok(store) = creance_proxy::decode_store(text.as_bytes())
    {
        println!(
            "  {} 个来源，{} 个节点。包含订阅地址和节点凭据。",
            store.sources.len(),
            store.count()
        );
    }
}

fn report(archive: &Archive) {
    println!(
        "身份资料清单 v{}，已保存的身份快照 {} 份",
        archive.version,
        archive.saved.len()
    );
    describe("当前环境", &archive.current);
    for (name, p) in &archive.saved {
        describe(&format!("快照 {name}"), p);
        if p.config.is_none() || p.guest.is_none() {
            println!("  该快照资料不完整，仅可取回现有记录，不能直接切换。");
        }
    }
    println!("未包含虚拟机磁盘、来宾登录状态、宿主工作区、系统钥匙串内容和运行记录。");
    println!("配置文件可能含手动填写的凭据。恢复会更新会话凭据，需重新应用节点并验证网络。");
    if archive.version == 1 {
        println!(
            "旧包只报告实际条目。缺失的节点库无法从包内找回，若有旧 sources.json 将恢复到 proxy/sources.json。"
        );
    }
}

fn capture(env: &Environment, snapshots: bool, sources: bool) -> Result<Archive, String> {
    let profile = env.profile();
    switch::require_settled(profile)?;
    let config_name = config_name(env.config_path())?;
    // Do not create lock files, proxy directories or default stores while
    // inspecting an existing profile. A second read also covers profiles
    // that have never acquired a lock and concurrent snapshot publication.
    let read = || Archive::capture(Path::new(profile), &config_name, snapshots, sources);
    let busy = "环境正在变更或无法确认状态，请等待操作完成后再导出。";
    if !crate::lifecycle::idle(profile) {
        return Err(busy.into());
    }
    let mut archive = read()?;
    if archive != read()? || !crate::lifecycle::idle(profile) {
        return Err(busy.into());
    }
    switch::require_settled(profile)?;
    prepare(&mut archive)?;
    report(&archive);
    Ok(archive)
}

// The raw bytes have already been compared. Reopen using the normal readers,
// so a successful import proves the product can consume each declared part.
pub(super) fn verify(root: &Path, name: &str, expected: &Persona) -> Result<(), String> {
    let dir = root.to_str().ok_or("恢复路径无效")?;
    if let Some(text) = &expected.config {
        let cfg = config::load(root.join(name).to_str().ok_or("配置路径无效")?)?;
        // A local reset preserves the original spelling (including a
        // trailing newline and any unknown fields) of a valid active config.
        if fs::read(root.join(name)).ok().as_deref() != Some(text.as_bytes())
            || encode(&cfg)? != encode(&config::decode(text.as_bytes())?)?
        {
            return Err("配置回读不一致".into());
        }
    }
    if let Some(text) = &expected.guest {
        let guest = Profile::load(dir)?.ok_or("未恢复身份记录")?;
        if encode(&guest)? != *text {
            return Err("身份回读不一致".into());
        }
    }
    if let Some(text) = &expected.sources
        && (!root.join("proxy/sources.json").is_file()
            || encode(&creance_proxy::load(dir)?)? != *text)
    {
        return Err("节点库回读不一致".into());
    }
    Ok(())
}

fn publish(archive: &Archive, target: &Path, name: &str) -> Result<(), String> {
    archive.publish(target, name, |stage| {
        verify(stage, name, &archive.current)?;
        for (persona, p) in &archive.saved {
            verify(&stage.join("bundles").join(persona), "config.json", p)?;
        }
        Ok(())
    })
}

pub fn export_archive(
    file: Option<&str>,
    snapshots: bool,
    sources: bool,
    preview: bool,
) -> Result<(), String> {
    let archive = capture(&Environment::current(), snapshots, sources)?;
    if preview {
        return Ok(());
    }
    let password = bundle_password()?;
    let bytes = archive.seal(&password)?;
    if Archive::open(&bytes, &password)? != archive {
        return Err("导出校验失败，未发布文件".into());
    }
    private::write_new_file(Path::new(file.ok_or("请提供 --file")?), &bytes)?;
    println!("身份包已导出并回读验证。导入需要支持 v2 清单的版本。");
    Ok(())
}

pub fn import_archive(file: &str, preview: bool) -> Result<(), String> {
    let bytes = fs::read(file).map_err(|e| format!("无法读取身份包（{e}）"))?;
    let mut archive = Archive::open(&bytes, &bundle_password()?)?;
    prepare(&mut archive)?;
    report(&archive);
    if !preview {
        let env = Environment::current();
        publish(
            &archive,
            Path::new(env.profile()),
            &config_name(env.config_path())?,
        )?;
        println!("已在新目录恢复并回读验证清单中的资料。尚未创建或启动虚拟机。");
    }
    Ok(())
}

pub fn save_persona(name: &str, sources: bool) -> Result<(), String> {
    let env = Environment::current();
    let profile = env.profile();
    let target = persona_dir(profile, name)?;
    require_grant(
        profile,
        &config::load(env.config_path())?,
        &format!("persona-use-{name}"),
    )?;
    let archive = capture(&env, false, sources)?;
    if archive.current.config.is_none() || archive.current.guest.is_none() {
        return Err(
            "保存可切换快照需要完整的配置和来宾身份。可使用 bundle-export 保存现有资料。".into(),
        );
    }
    let parent = Path::new(profile).join("bundles");
    use std::os::unix::fs::DirBuilderExt;
    match fs::DirBuilder::new().mode(0o700).create(&parent) {
        Ok(()) => {}
        Err(e)
            if e.kind() == std::io::ErrorKind::AlreadyExists
                && parent.symlink_metadata().is_ok_and(|m| m.is_dir()) => {}
        Err(e) => return Err(format!("无法创建快照目录（{e}）")),
    }
    publish(&archive, Path::new(&target), "config.json")?;
    println!("已保存本机身份快照 {name}。快照是私有文件，未加密。");
    Ok(())
}

/// Validate the selection without touching the active identity. Only a new
/// store is installed. A matching existing store keeps its local credentials.
pub(super) fn selected_persona(root: &str, dir: &str, active: &Persona) -> Result<Persona, String> {
    let parent = Path::new(root).join("bundles");
    if !parent.symlink_metadata().is_ok_and(|m| m.is_dir()) {
        return Err("身份快照目录无效".into());
    }
    let mut saved = Archive::capture(Path::new(dir), "config.json", false, true)?.current;
    portable(&mut saved)?;
    if saved.config.is_none() || saved.guest.is_none() {
        return Err("身份快照缺少配置或来宾身份，已停止切换。".into());
    }
    if let Some(source) = &saved.sources {
        let wanted = creance_proxy::decode_store(source.as_bytes())?;
        if let Some(existing) = &active.sources {
            let original = creance_proxy::decode_store(existing.as_bytes())?;
            if encode(&original.sources)? != encode(&wanted.sources)?
                || original.selected != wanted.selected
                || original.chain != wanted.chain
                || !Path::new(root).join("proxy/sources.json").is_file()
            {
                return Err("当前节点库与快照不一致，拒绝覆盖。请将快照导入独立的新环境。".into());
            }
        }
    } else if active.sources.is_some() {
        println!("快照未包含节点库，保留现有节点库。请重新选择并验证出口。");
    }
    if active.sources.is_some() {
        saved.sources = None;
    }
    Ok(saved)
}
