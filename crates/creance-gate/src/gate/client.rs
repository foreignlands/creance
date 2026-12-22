use super::*;

/// Convenience: closes the gate and removes its record (the daemon then
/// retires on its own), and cuts the tunnel right away — the closed wire
/// must not depend on a daemon that may already be gone (F-019), nor on
/// the pid file's survival (F-026's signature reaping).
pub fn close_and_remove(profile: &str, instance_dir: &str, port: u16) -> Result<(), String> {
    let record_path = creance_vm::paths::join(instance_dir, "cage-gate.json");
    let _lock = if Path::new(instance_dir)
        .try_exists()
        .map_err(|e| e.to_string())?
    {
        Some(daemon::record_lock(instance_dir)?)
    } else {
        None
    };
    let client = GateClient::open(instance_dir).ok();
    let recorded_port = client
        .as_ref()
        .map(|c| recorded_proxy_port(&c.record))
        .unwrap_or(port);
    if let Some(client) = client {
        let _ = client.close("宿主请求关闭");
    }
    let _ = std::fs::remove_file(&record_path);
    let _ = creance_vm::tunnel::stop(profile);
    let instance = Path::new(instance_dir)
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default();
    creance_vm::tunnel::reap_orphans(profile, &instance, recorded_port);
    if recorded_port != port {
        creance_vm::tunnel::reap_orphans(profile, &instance, port);
    }
    Ok(())
}

/// A verified, pinned run. No operation switches to a newer record or
/// sends credentials to a socket supplied by a second lookup.
pub struct BoundGate {
    client: GateClient,
    instance_dir: String,
    config_path: String,
}

impl BoundGate {
    pub(super) fn bind(
        client: GateClient,
        instance_dir: &str,
        config_path: &str,
    ) -> Result<Self, String> {
        let record = &client.record;
        if record.config_id != daemon::config_id(config_path)
            || record.proxy_port == 0
            || record.tcp_port == 0
        {
            return Err("闸门记录缺少配置归属或与所选配置不一致，请先停止原环境".into());
        }
        let gate = Self {
            client,
            instance_dir: instance_dir.to_owned(),
            config_path: config_path.to_owned(),
        };
        gate.status()?;
        Ok(gate)
    }

    /// The endpoint verified against the currently published daemon.
    pub fn proxy_port(&self) -> u16 {
        self.client.record.proxy_port
    }

    pub fn status(&self) -> Result<GateStatus, String> {
        self.client.require_current(&self.instance_dir)?;
        // Unlike legacy /status, the host-only endpoint checks all fields
        // against startup memory. Editing config_id on disk cannot rebind.
        let status = self.client.call("GET", "/binding", None)?;
        self.client.require_current(&self.instance_dir)?;
        if status.run_id != self.client.record.run_id {
            return Err("闸门进程与记录不一致".into());
        }
        Ok(status)
    }

    pub fn control_material(&self) -> Result<(u16, &str), String> {
        self.status()?;
        Ok((self.client.record.tcp_port, &self.client.record.token))
    }

    /// The caller holds the record lock throughout the handoff.
    pub(super) fn retire_for_relocation(&self) -> Result<(), String> {
        self.client.close("代理端点改派，重建闸门守护进程")?;
        self.client.remove_current(&self.instance_dir)
    }

    pub fn sync_proxy_revision(&self) -> Result<GateStatus, String> {
        self.client.require_current(&self.instance_dir)?;
        self.client.raw_control(r#"{"action":"proxy-revision"}"#)
    }

    pub fn plugin_call(&self, name: &str, args: &[String]) -> Result<serde_json::Value, String> {
        self.client.require_current(&self.instance_dir)?;
        let body =
            serde_json::json!({ "action": "plugin", "plugin": name, "args": args }).to_string();
        let raw = self.client.call_raw("POST", "/control", Some(&body))?;
        serde_json::from_slice(&raw).map_err(|e| e.to_string())
    }

    pub fn begin_check(&self) -> Result<GateStatus, String> {
        self.client.require_current(&self.instance_dir)?;
        self.client.raw_control(r#"{"action":"check"}"#)
    }

    fn require_sample(&self, sampled: &Config) -> Result<(), String> {
        self.client.require_current(&self.instance_dir)?;
        let profile = Path::new(&self.config_path)
            .parent()
            .and_then(Path::to_str)
            .ok_or("无效配置目录")?;
        if daemon::selected_config(profile, &self.config_path)? != self.config_path
            || config::load(&self.config_path)? != *sampled
            || creance_proxy::applied(
                profile,
                &sampled.resolved_proxy_url()?,
                &sampled.proxy_revision,
            )?
            .port
                != self.proxy_port()
        {
            return Err("出口检测后配置或代理端口已变更，请重新检查".into());
        }
        Ok(())
    }

    /// Bind the grant to the exact configuration used to collect evidence,
    /// the authenticated run, and this request's own check window (F-036).
    pub fn grant(
        &self,
        checks: &std::collections::BTreeMap<String, String>,
        sampled: &Config,
    ) -> Result<GateStatus, String> {
        let _lock = daemon::record_lock(&self.instance_dir)?;
        // If a different run won the record, leave both gates alone.
        self.client.require_current(&self.instance_dir)?;
        let submit = || {
            self.require_sample(sampled)?;
            self.sync_proxy_revision()?;
            self.require_sample(sampled)?;
            let status = self.begin_check()?;
            if status.run_id != self.client.record.run_id || status.check_id.is_empty() {
                return Err("检测窗口与当前闸门不一致".into());
            }
            self.require_sample(sampled)?;
            let created_at = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0);
            let body = serde_json::json!({
                "action": "grant",
                "report_id": status.check_id,
                "report": {
                    "report_id": status.check_id,
                    "run_id": self.client.record.run_id,
                    "created_at": created_at,
                    "checks": checks,
                },
            });
            let granted = self.client.raw_control(&body.to_string())?;
            self.require_sample(sampled)?;
            if granted.state != GateState::Open || granted.run_id != self.client.record.run_id {
                return Err("无法确认本次闸门授权".into());
            }
            Ok(granted)
        };
        submit().inspect_err(|_| {
            let _ = self.client.close("授权未完成，请重新检查");
        })
    }
}

/// A host-side client for one gate record: the calls `creance proxy-stop` and
/// the workbench make against every running instance's gate.
pub struct GateClient {
    pub record: GateRecord,
}

impl GateClient {
    /// Loads the newest record in `instance_dir`, if any.
    pub fn open(instance_dir: &str) -> Result<GateClient, String> {
        let path = Path::new(instance_dir).join("cage-gate.json");
        Self::read_record(&path).map(|record| Self { record })
    }

    pub(super) fn find(instance_dir: &str) -> Result<Option<Self>, String> {
        match Path::new(instance_dir)
            .join("cage-gate.json")
            .symlink_metadata()
        {
            Ok(_) => Self::open(instance_dir).map(Some),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }

    fn record_file(path: &Path) -> Result<(std::fs::File, std::fs::Metadata), String> {
        use std::os::unix::fs::OpenOptionsExt;
        let file = std::fs::File::options()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK)
            .open(path)
            .map_err(|e| e.to_string())?;
        let meta = file.metadata().map_err(|e| e.to_string())?;
        if !meta.is_file() {
            return Err("闸门记录必须是私有常规文件".into());
        }
        Ok((file, meta))
    }

    /// A non-private record can prove only which run must cut its own
    /// wire. No socket, token, port or configuration is accepted here.
    pub(super) fn names_run_for_cleanup(path: &Path, run_id: &str) -> bool {
        #[derive(Deserialize)]
        struct Owner {
            run_id: String,
        }
        Self::record_file(path)
            .and_then(|(file, _)| Self::decode_record::<Owner>(file))
            .is_ok_and(|owner| owner.run_id == run_id)
    }

    pub(super) fn read_record(path: &Path) -> Result<GateRecord, String> {
        use std::os::unix::fs::PermissionsExt;
        let (file, meta) = Self::record_file(path)?;
        if meta.permissions().mode() & 0o077 != 0 {
            return Err("闸门记录必须是私有常规文件".into());
        }
        Self::decode_record(file)
    }

    fn decode_record<T: serde::de::DeserializeOwned>(file: std::fs::File) -> Result<T, String> {
        let mut bytes = Vec::new();
        file.take(4097)
            .read_to_end(&mut bytes)
            .map_err(|e| e.to_string())?;
        if bytes.len() > 4096 {
            return Err("gate record too large".into());
        }
        serde_json::from_slice(&bytes).map_err(|_| "闸门记录无效，请停止原环境后重试".into())
    }

    fn require_current(&self, instance_dir: &str) -> Result<(), String> {
        if Self::open(instance_dir)?.record != self.record {
            return Err("闸门记录已更换，请重新检查".into());
        }
        Ok(())
    }

    /// The caller holds the record lock.
    pub(super) fn remove_current(&self, instance_dir: &str) -> Result<(), String> {
        self.require_current(instance_dir)?;
        std::fs::remove_file(Path::new(instance_dir).join("cage-gate.json"))
            .map_err(|e| e.to_string())
    }

    fn call_raw(&self, method: &str, path: &str, body: Option<&str>) -> Result<Vec<u8>, String> {
        use std::os::unix::net::UnixStream;
        let mut stream = UnixStream::connect(&self.record.socket)
            .map_err(|_| "gate control socket unreachable".to_owned())?;
        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
        let mut request = format!(
            "{method} {path} HTTP/1.1\r\nHost: gate\r\nAuthorization: Bearer {}\r\nConnection: close\r\n",
            self.record.token
        );
        if let Some(body) = body {
            request.push_str(&format!("Content-Length: {}\r\n\r\n{body}", body.len()));
        } else {
            request.push_str("\r\n");
        }
        stream
            .write_all(request.as_bytes())
            .map_err(|e| e.to_string())?;
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).map_err(|e| e.to_string())?;
        let split = raw
            .windows(4)
            .position(|w| w == b"\r\n\r\n")
            .ok_or("invalid gate response")?;
        let head = String::from_utf8_lossy(&raw[..split]).into_owned();
        let status: u16 = head
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .and_then(|s| s.parse().ok())
            .ok_or("invalid gate response")?;
        let body_bytes = raw[split + 4..].to_vec();
        if !(200..300).contains(&status) {
            let detail = String::from_utf8_lossy(&body_bytes).into_owned();
            return Err(format!("gate returned HTTP {status}: {detail}"));
        }
        Ok(body_bytes)
    }

    fn call(&self, method: &str, path: &str, body: Option<&str>) -> Result<GateStatus, String> {
        serde_json::from_slice(&self.call_raw(method, path, body)?).map_err(|e| e.to_string())
    }

    pub fn close(&self, reason: &str) -> Result<GateStatus, String> {
        let body = serde_json::json!({ "action": "close", "reason": reason });
        self.call("POST", "/control", Some(&body.to_string()))
    }

    fn raw_control(&self, body: &str) -> Result<GateStatus, String> {
        self.call("POST", "/control", Some(body))
    }
}

/// A proxy writer holds the store lock, so no fresh gate can publish.
/// Verify all serving records before sending even the first close. Keep
/// their instance locks until the last reply. Shutdown alone is allowed
/// to close a legacy daemon without first proving its configuration.
pub fn revoke_config(profile: &str, config_path: &str) -> Result<(), String> {
    use std::io::ErrorKind;
    let root = creance_vm::vm::instances_root(profile);
    let candidates = match std::fs::read_dir(root) {
        Ok(entries) => Some(entries),
        Err(e) if e.kind() == ErrorKind::NotFound => None,
        Err(e) => return Err(e.to_string()),
    };
    let verify = |entry: std::io::Result<std::fs::DirEntry>| {
        let entry = entry.map_err(|e| e.to_string())?;
        let dir = entry.path();
        if !entry.file_type().map_err(|e| e.to_string())?.is_dir() {
            return Ok(None);
        }
        match dir.join("cage-gate.json").symlink_metadata() {
            Ok(_) => {}
            Err(e) if e.kind() == ErrorKind::NotFound => return Ok(None),
            Err(e) => return Err(e.to_string()),
        }
        let instance = dir.to_str().ok_or("实例目录无效")?;
        let lock = daemon::try_record_lock(instance)?;
        let client = GateClient::open(instance)?;
        if !daemon::socket_live(&client.record)? {
            return Ok(None);
        }
        let path = daemon::selected_config(profile, config_path)?;
        BoundGate::bind(client, instance, &path).map(|gate| Some((lock, gate)))
    };
    let gates = candidates
        .into_iter()
        .flatten()
        .filter_map(|entry| verify(entry).transpose())
        .collect::<Result<Vec<_>, _>>()?;
    // gate.pid is shared across the profile, not one PID per directory.
    if gates.is_empty()
        && creance_vm::pidfile::alive(&creance_vm::pidfile::proxy_pid_file(profile, "gate.pid"))
    {
        return Err("闸门进程仍在运行但无法确认配置归属，请稍后重试".into());
    }
    for (_, gate) in &gates {
        gate.client.require_current(&gate.instance_dir)?;
        gate.client.close("代理配置变更，等待重新检测")?;
    }
    Ok(())
}

/// Closes every gate recorded under the profile's instance root (per backend) — the
/// `creance proxy-stop` companion so VMs drop their networking the moment
/// the core goes away. A record whose socket no longer answers is stale
/// (F-019): its daemon is gone, so the record goes too — nothing else
/// would clean it, and a live-looking corpse would mask a missing gate.
pub fn close_gates(profile: &str) -> Result<(), String> {
    let lima = creance_vm::vm::instances_root(profile);
    let mut last = None;
    if let Ok(entries) = std::fs::read_dir(&lima) {
        for entry in entries.flatten() {
            let instance_dir = entry.path().to_string_lossy().into_owned();
            let record = Path::new(&instance_dir).join("cage-gate.json");
            if record.exists() {
                // F-029: the same connect-level evidence everywhere — a
                // dead daemon's record is cleaned here, a serving (or
                // merely slow) one gets its close command and errors count.
                let close = || {
                    let _lock = daemon::record_lock(&instance_dir)?;
                    if let Some(client) = GateClient::find(&instance_dir)? {
                        if daemon::socket_live(&client.record)? {
                            client.close("代理核心停止或重启，等待重新检测")?;
                        } else {
                            client.remove_current(&instance_dir)?;
                        }
                    }
                    Ok(())
                };
                if let Err(e) = close() {
                    last = Some(e);
                }
            }
        }
    }
    last.map_or(Ok(()), Err)
}
