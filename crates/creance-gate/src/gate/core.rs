use super::probe::{
    CONFIRM_BUDGET, Fault, GuestVerdict, Observed, PROBE_BUDGET, PUSH_BUDGET, RESTART_BUDGET,
    SessionGuest, WireFacts, parse_verdict, wire_health,
};
use super::*;

/// The two kinds of material the watchdog sends into the guest. Also the
/// index of the push's in-flight flag.
#[derive(Clone, Copy)]
pub(super) enum PushKind {
    Control = 0,
    Wire = 1,
}

fn status_json(s: &GateStatus) -> Vec<u8> {
    serde_json::to_vec(s).unwrap_or_else(|_| error_json("status serialize failed"))
}

impl Gate {
    /// Close the gate. `inner.close` advances the epoch, which retires every
    /// sample and streak of the closed authorization at once: `EvidenceState`
    /// is scoped by epoch, so this path must NOT touch the evidence slot.
    /// Re-stamping or clearing it here is what let a late sample pass as
    /// current (F-142), and it also raced the tick that holds the slot.
    /// The same goes for the probe state: a closed authorization's guest
    /// verdict is stale by its epoch.
    fn close_with(&self, inner: &mut GateInner, reason: &str) {
        inner.close(reason);
    }

    fn close_locked(&self, reason: &str) {
        let mut inner = lock_or_recover(&self.inner);
        self.close_with(&mut inner, reason);
    }

    /// The host's own facts about the wire: whether the material marker says
    /// the guest holds the current material, whether the transport is alive,
    /// and whether that transport is the vsock bridge. The bridge is the
    /// transport exactly while it is held: it is only ever started in the
    /// vsock form, and the closed branch and the path's repair both drop it.
    fn host_facts(&self) -> (bool, bool, bool) {
        let vsock_active = lock_or_recover(&self.vbridge).is_some();
        let tunnel_pid = creance_vm::pidfile::proxy_pid_file(&self.profile_dir, "tunnel.pid");
        let transport_ready = if vsock_active {
            true
        } else {
            creance_vm::pidfile::alive(&tunnel_pid)
        };
        let expected = if vsock_active {
            format!("PORT={}", self.proxy_port)
        } else {
            format!("PORT={}\nMIGRATE-v1", self.proxy_port)
        };
        let marker = Path::new(&self.record_path)
            .parent()
            .map(|p| p.join(".wire-synced"));
        let material_ready = marker
            .and_then(|m| std::fs::read_to_string(m).ok())
            .map(|m| m.trim() == expected)
            .unwrap_or(false);
        (material_ready, transport_ready, vsock_active)
    }

    /// Attaches the wire health to a status snapshot. Host facts come from
    /// disk and process state, the guest's word from the probe state — but
    /// only a verdict of the authorization this snapshot reports
    /// (`status.epoch`). Lock order is inner → probe: the watchdog never
    /// holds the probe lock while it takes the inner one.
    fn attach_wire(&self, status: GateStatus) -> GateStatus {
        let (material_ready, transport_ready, vsock) = self.host_facts();
        let (policy, guest, repair, slow_rounds) = {
            let probe = lock_or_recover(&self.probe);
            (
                probe.policy,
                probe.confirmed_for(status.epoch),
                probe.repair_for(status.epoch),
                probe.slow_rounds(status.epoch),
            )
        };
        let wire = wire_health(
            &WireFacts {
                closed: status.state == GateState::Closed,
                material_ready,
                transport_ready,
                vsock,
                guest,
                repair,
                slow_rounds,
            },
            &policy,
        );
        GateStatus { wire, ..status }
    }

    /// The script that lands material in the guest. It ends with zero only
    /// when the file reads back as written, so a push the transport
    /// reports as ended well is a push the guest took — not merely one
    /// that came back in time (F-150: a script whose write had failed
    /// still exited zero, because a forwarder restart that tolerates
    /// failure came after it). Whatever stands at the path goes first —
    /// a file left from an earlier push, a symlink, a FIFO with no reader
    /// (which held the write until the push ran out of time: `up` waited
    /// 223 seconds on a real machine, 2026-12-14). What lands is created
    /// under `umask 077` and made 0600 outright, so it is the session
    /// user's alone whether or not a file was there (F-156, F-164).
    /// `before` runs ahead of the write; `after` runs behind it and never
    /// decides the exit.
    pub(super) fn landing(before: &str, file: &str, write: &str, after: &str) -> String {
        format!(
            "{before}umask 077; rm -f \"{file}\" && {write} > \"{file}\" && chmod 600 \"{file}\" && [ \"$(cat \"{file}\")\" = \"$({write})\" ] && {{ {after}; }}"
        )
    }

    /// Sends control or wire material into the guest — from a thread of
    /// its own, never from the watchdog's. The watchdog is the one thread
    /// that enforces the lease, the hard cap, the fuse and the cut after a
    /// close; waiting there for a guest call suspended all four for as
    /// long as the guest cared to stall (F-146). The push is bounded by
    /// [`PUSH_BUDGET`] and one push of a kind is in flight at a time. The
    /// marker is written only when the guest took the material and this
    /// gate still owns the record: a push that failed, ran out of time or
    /// belongs to a superseded daemon leaves the marker alone and the next
    /// throttle window tries again.
    pub(super) fn push_material(
        self: &Arc<Self>,
        kind: PushKind,
        script: String,
        marker: &Path,
        expected: String,
    ) {
        let slot = kind as usize;
        if self.push_inflight[slot].swap(true, Ordering::AcqRel) {
            return;
        }
        let gate = Arc::downgrade(self);
        let guest = lock_or_recover(&self.guest).clone();
        let marker = marker.to_path_buf();
        std::thread::spawn(move || {
            let Some(gate) = gate.upgrade() else {
                return;
            };
            let taken = guest.push_material(&script, PUSH_BUDGET).is_ok() && gate.binding_matches();
            if taken {
                let _ = std::fs::write(&marker, &expected);
            }
            gate.push_inflight[slot].store(false, Ordering::Release);
        });
    }

    /// Starts a gate: creates the record in `instance_dir` (socket path,
    /// token, run id) and spawns the control server. The returned handle
    /// owns the gate's lifetime — dropping it stops the server and removes
    /// the socket directory.
    pub fn start(
        instance_dir: &str,
        config_path: &str,
        profile_dir: &str,
        instance: &str,
        proxy_port: u16,
    ) -> Result<GateHandle, String> {
        let config_path = daemon::selected_config(profile_dir, config_path)?;
        if proxy_port == 0 {
            return Err("闸门代理端口无效".into());
        }
        let _lock = daemon::record_lock(instance_dir)?;
        let record_path = Path::new(instance_dir).join("cage-gate.json");
        if record_path.try_exists().map_err(|e| e.to_string())? {
            return Err("闸门记录已存在，拒绝覆盖".into());
        }
        let token = creance_proxy::token();
        let run_id = creance_proxy::token()[..32].to_owned();
        let sock_dir =
            std::env::temp_dir().join(format!("gate-{}", creance_proxy::token()[..8].to_owned()));
        creance_vm::private::ensure_private_dir(sock_dir.to_string_lossy().as_ref())
            .map_err(|e| e.to_string())?;
        let socket = sock_dir.join("control.sock").to_string_lossy().into_owned();
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).map_err(|e| e.to_string())?;
        creance_vm::private::protect_file(&socket).map_err(|e| e.to_string())?;
        // Guest 认证桥：loopback TCP 控制口，由 ssh -R 转进 guest——
        // restrict=on 下仍走 ssh 信道，guest 持 token 才能调用。
        let tcp = std::net::TcpListener::bind((std::net::Ipv4Addr::LOCALHOST, 0))
            .map_err(|e| e.to_string())?;
        let tcp_port = tcp.local_addr().map_err(|e| e.to_string())?.port();

        let record = GateRecord {
            socket: socket.clone(),
            token: token.clone(),
            run_id: run_id.clone(),
            config_id: daemon::config_id(&config_path),
            tcp_port,
            proxy_port,
        };
        // A second startup, including a directly invoked daemon, cannot
        // replace a live record even between the initial check and publish.
        let recorded = daemon::publish(profile_dir, instance_dir, &config_path, &record)
            .inspect_err(|_| {
                let _ = std::fs::remove_file(&socket);
                let _ = std::fs::remove_dir(&sock_dir);
            })?;

        // 0.9.4 路线修正：ssh -R 恢复为唯一默认数据面。vsock 的
        // bind/listen 成功不等于 guest→host 传输可用（嵌套虚拟化与
        // 部分内核上连接直接 reset），而 daemon 没有健康证据触发
        // fallback——wire 会静默坏死。ssh -R 复用已存在、已认证、
        // 跨 QEMU/Lima 一致的通道；vsock 代码保留但不再被选择，
        // 直到有端到端健康探针。Lima/macOS 与 legacy 记录本就读 0。
        let hw_cid: u32 = 0;

        let gate = Arc::new(Gate {
            profile_dir: profile_dir.to_owned(),
            instance: instance.to_owned(),
            proxy_port,
            run_id,
            token,
            inner: Mutex::new(GateInner {
                state: GateState::Closed,
                reason: String::new(),
                epoch: 0,
                opened_at: None,
                lease_started_at: None,
                lease: CHECK_LEASE,
                authorized_at: None,
                open_max: OPEN_MAX,
                report: None,
                check_id: String::new(),
                counts: std::collections::BTreeMap::new(),
                recorded,
            }),
            shutdown: AtomicBool::new(false),
            config_path,
            record_path: record_path.to_string_lossy().into_owned(),
            socket_path: socket.clone(),
            listener: Mutex::new(Some(listener)),
            tcp_listener: Mutex::new(Some(tcp)),
            tcp_port,
            evidence: Mutex::new(EvidenceState::default()),
            probe: Mutex::new(ProbeState::default()),
            guest: Mutex::new(Arc::new(SessionGuest {
                profile: profile_dir.to_owned(),
                instance: instance.to_owned(),
            })),
            push_inflight: Default::default(),
            hw_cid,
            vbridge: Mutex::new(None),
            cbridge: Mutex::new(None),
        });

        // The lease watchdog: a gate left open (or checking) without renewal
        // closes itself with a fixed reason. It holds only a Weak reference
        // so a dropped handle fully retires the gate.
        let watchdog = Arc::downgrade(&gate);
        std::thread::spawn(move || {
            // 0.6.x 常驻巡检/自动熔断：在闸开着的每个 tick 采样核心存活
            // （loopback TCP connect 到托管核心监听）。连续 FUSE_TICKS 个
            // tick（≈1.5s）不可达 → 熔断关闸；closed 分支下一个 tick 把
            // wire 切断——端到端 ≤2s。零泄漏由 guest 侧 iptables 兜底
            // （guest 本就只有 NAT 主机白名单 + 隧道一条路）。
            let mut core_down_ticks = 0u32;
            // First material push is due on the first tick: the old 0-start
            // made every fresh gate wait ten seconds before the guest even
            // had a chance to receive control/wire material. Failures still
            // reset to zero and keep the twenty-tick retry throttle.
            let mut gate_sync_ticks = 19u32;
            let mut wire_sync_ticks = 19u32;
            loop {
                std::thread::sleep(Duration::from_millis(500));
                let Some(watchdog) = watchdog.upgrade() else {
                    return;
                };
                if watchdog.shutdown.load(Ordering::Relaxed) {
                    return;
                }
                let mut inner = lock_or_recover(&watchdog.inner);
                if let Some(authorized) = inner.authorized_at
                    && authorized.elapsed() > inner.open_max
                {
                    watchdog
                        .close_with(&mut inner, "单次授权硬上限（30 分钟）到期，需重新检查授权");
                }
                if let (Some(opened), lease) = (inner.opened_at, inner.lease)
                    && inner.lease_started_at.unwrap_or(opened).elapsed() > lease
                {
                    watchdog.close_with(&mut inner, "检测租期到期，等待重新检查");
                }
                // 0.4: the VM's wire follows the gate. Closed gate → the ssh -R
                // tunnel must be down; Open/Checking → it must be up. Healing is
                // one-way (we cut, we do not silently re-raise). Reaping backs
                // the stop with a signature sweep so the cut holds even when the
                // pid file was lost (F-026). Only the canonical daemon moves the
                // wire (F-028): a renamed-over loser must neither cut nor raise
                // what the winner owns — its main loop retires it within a tick.
                let closed = inner.state == GateState::Closed;
                let open = inner.state == GateState::Open;
                drop(inner);
                if !watchdog.binding_matches() {
                    watchdog.cut_unverified_wire();
                    continue;
                }
                // Guest 认证桥不是 egress——daemon 活着就转发（gate
                // Closed 时 guest 仍可调白名单插件），只随 daemon 死。
                if watchdog.tcp_port != 0 {
                    // Control plane over vsock (host-channel hygiene): a
                    // second AF_VSOCK bridge on the daemon's tcp_port
                    // replaces the permanent gatebridge ssh -R — no
                    // long-lived forwarding process left in the host's
                    // ps. ssh -R remains the fallback when the host has
                    // no vhost-vsock, and for legacy/macOS instances.
                    let cbridged = if watchdog.hw_cid != 0 {
                        {
                            let mut cb = lock_or_recover(&watchdog.cbridge);
                            if cb.is_none() {
                                match super::vsock::VsockBridge::start(watchdog.tcp_port) {
                                    Ok(b) => {
                                        *cb = Some(b);
                                        let _ = creance_vm::tunnel::stop_named(
                                            &watchdog.profile_dir,
                                            "gatebridge",
                                        );
                                    }
                                    Err(_) => {
                                        let _ = creance_vm::tunnel::ensure_named(
                                            &watchdog.profile_dir,
                                            &watchdog.instance,
                                            watchdog.tcp_port,
                                            "gatebridge",
                                        );
                                    }
                                }
                            }
                            cb.is_some()
                        }
                    } else {
                        let _ = creance_vm::tunnel::ensure_named(
                            &watchdog.profile_dir,
                            &watchdog.instance,
                            watchdog.tcp_port,
                            "gatebridge",
                        );
                        false
                    };
                    // `~/.creance-gate` goes stale whenever a NEW record
                    // supersedes the one `up` synced (fresh tcp_port +
                    // token — e.g. daemon restarted without `up`). Push
                    // the material once per record content; the marker
                    // tracks what actually landed guest-side. First attempt lands on the first watchdog tick; retries then keep the
                    // ~10s throttle — a powered-off guest fails fast.
                    gate_sync_ticks += 1;
                    let marker = Path::new(&watchdog.record_path)
                        .parent()
                        .map(|p| p.join(".gate-synced"));
                    let expected = format!("{}:{}", watchdog.tcp_port, watchdog.token);
                    if let Some(marker) = marker {
                        let synced = std::fs::read_to_string(&marker)
                            .map(|m| m.trim() == expected)
                            .unwrap_or(false);
                        if !synced && gate_sync_ticks >= 20 {
                            gate_sync_ticks = 0;
                            // The forwarder restart rides along ONLY when
                            // the control plane is actually on vsock — in
                            // the ssh -R fallback the guest port already
                            // belongs to the tunnel and a competing socat
                            // bind would fight it (F-A1's shape on the
                            // control wire). The same predicate pushes the
                            // ~/.creance-vsock marker the unit's second
                            // ConditionPathExists arms on (M-A4: systemd
                            // re-fires enabled units at boot on its own —
                            // the restart guard alone could not stop a
                            // fallback-path boot trigger); a stale marker
                            // is swept on the fallback write.
                            let restart = if cbridged {
                                "; touch \"$HOME/.creance-vsock\"; systemctl --user restart creance-gatewire 2>/dev/null || true"
                            } else {
                                // Fallback: sweep the marker AND stop a
                                // unit a stale marker may already have
                                // fired this boot — a running socat
                                // ignores later file deletes and would
                                // hold its stale port until reboot.
                                "; rm -f \"$HOME/.creance-vsock\"; systemctl --user stop creance-gatewire 2>/dev/null || true"
                            };
                            watchdog.push_material(
                                PushKind::Control,
                                Self::landing(
                                    "",
                                    "$HOME/.creance-gate",
                                    &super::control_material(watchdog.tcp_port, &watchdog.token),
                                    restart.trim_start_matches("; "),
                                ),
                                &marker,
                                expected,
                            );
                        }
                    }
                }
                if closed {
                    let _ = creance_vm::tunnel::stop(&watchdog.profile_dir);
                    creance_vm::tunnel::reap_orphans(
                        &watchdog.profile_dir,
                        &watchdog.instance,
                        watchdog.proxy_port,
                    );
                    // Own-wire cut: dropping the bridge closes the
                    // listener and every live splice (stop flag, quarter-
                    // second poll granularity).
                    lock_or_recover(&watchdog.vbridge).take();
                } else if watchdog.hw_cid != 0 {
                    // Own-wire dataplane (hw_cid > 0): the AF_VSOCK
                    // bridge, with the ssh -R tunnel as the recorded
                    // fallback when the host lacks /dev/vhost-vsock.
                    let bridge_active = {
                        let mut vb = lock_or_recover(&watchdog.vbridge);
                        if vb.is_none() {
                            match super::vsock::VsockBridge::start(watchdog.proxy_port) {
                                Ok(b) => {
                                    *vb = Some(b);
                                    // The ssh -R fallback may have served
                                    // earlier ticks of THIS open session —
                                    // retire it so the guest port belongs to
                                    // the own-wire forwarder alone (the
                                    // unit's Restart=always heals the brief
                                    // teardown race). A no-op when the
                                    // fallback never ran.
                                    let _ = creance_vm::tunnel::stop(&watchdog.profile_dir);
                                }
                                Err(_) => {
                                    let _ = creance_vm::tunnel::ensure(
                                        &watchdog.profile_dir,
                                        &watchdog.instance,
                                        watchdog.proxy_port,
                                    );
                                }
                            }
                        }
                        vb.is_some()
                    };
                    // Guest forwarder material: the user unit's env file
                    // (~/.creance-wire = PORT=…) pushed like .creance-gate,
                    // first-tick then throttled, marked .wire-synced on success. Only when
                    // the bridge is actually serving: the ssh -R fallback
                    // already lands the port inside the guest, and a socat
                    // bind on the same port would fight it (F-A1).
                    if bridge_active {
                        wire_sync_ticks += 1;
                        let marker = Path::new(&watchdog.record_path)
                            .parent()
                            .map(|p| p.join(".wire-synced"));
                        let expected = format!("PORT={}", watchdog.proxy_port);
                        if let Some(marker) = marker {
                            let synced = std::fs::read_to_string(&marker)
                                .map(|m| m.trim() == expected)
                                .unwrap_or(false);
                            if !synced && wire_sync_ticks >= 20 {
                                wire_sync_ticks = 0;
                                let auth = creance_proxy::load(&watchdog.profile_dir)
                                    .map(|st| st.auth)
                                    .unwrap_or_default();
                                watchdog.push_material(
                                    PushKind::Wire,
                                    Self::landing(
                                        "",
                                        "$HOME/.creance-wire",
                                        &format!(
                                            "printf 'PORT=%s\\nAUTH=%s\\n' '{}' '{}'",
                                            watchdog.proxy_port, auth
                                        ),
                                        "systemctl --user restart creance-wire 2>/dev/null || true",
                                    ),
                                    &marker,
                                    expected,
                                );
                            }
                        }
                    }
                } else {
                    let _ = creance_vm::tunnel::ensure(
                        &watchdog.profile_dir,
                        &watchdog.instance,
                        watchdog.proxy_port,
                    );
                    // ssh -R fallback 路同样需要 wire 材料（0.9.4 TUN 出口
                    // 核心的包装器读 PORT+AUTH）——但不 restart forwarder：
                    // ssh -R 已占用 guest 端口，socat 绑定会打起来（F-A1）。
                    wire_sync_ticks += 1;
                    let marker = Path::new(&watchdog.record_path)
                        .parent()
                        .map(|p| p.join(".wire-synced"));
                    let expected = format!("PORT={}\nMIGRATE-v1", watchdog.proxy_port);
                    if let Some(marker) = marker {
                        let synced = std::fs::read_to_string(&marker)
                            .map(|m| m.trim() == expected)
                            .unwrap_or(false);
                        if !synced && wire_sync_ticks >= 20 {
                            wire_sync_ticks = 0;
                            let auth = creance_proxy::load(&watchdog.profile_dir)
                                .map(|st| st.auth)
                                .unwrap_or_default();
                            watchdog.push_material(
                                PushKind::Wire,
                                Self::landing(
                                    "rm -f \"$HOME/.creance-vsock\"; systemctl --user stop creance-wire 2>/dev/null || true; ",
                                    "$HOME/.creance-wire",
                                    &format!(
                                        "printf 'PORT=%s\\nAUTH=%s\\n' '{}' '{}'",
                                        watchdog.proxy_port, auth
                                    ),
                                    ":",
                                ),
                                &marker,
                                expected,
                            );
                        }
                    }
                }
                if !closed {
                    // 熔断采样：连接被拒瞬间返回（常见死核心形态）；一个
                    // 存活监听则每 tick 清零计数。只在 Open 态计数——
                    // Checking 有自己的租期，不在此误熔断启动竞态。
                    let core_up = !open
                        || std::net::TcpStream::connect_timeout(
                            &std::net::SocketAddr::from(([127, 0, 0, 1], watchdog.proxy_port)),
                            Duration::from_millis(250),
                        )
                        .is_ok();
                    if core_up {
                        core_down_ticks = 0;
                    } else {
                        core_down_ticks += 1;
                        if core_down_ticks >= 3 {
                            watchdog.close_locked("代理核心不可达，自动熔断");
                            core_down_ticks = 0;
                        }
                    }
                }
                // 客体侧通路确认（F-144）：宿主的三件事实（材料标记、隧道
                // pidfile、核心监听）在环境重启后可以全部为真，而客体的
                // 出口路由已经不在——供给重放重启 networkd，清掉了已经起身
                // 的 TUN 核心的规则，之后无人再建。所以「就绪」必须由客体
                // 自己说：闸开着时在客体里实测，结论按授权代际记录。客体
                // 报告「路由缺失」时，以客体会话用户自己的身份结束出口核心
                // 进程，由 systemd 重起它——客体里没有特权可用，也不需要。
                // 报告隧道不通时，把通路的宿主这一头重新拉起。
                // 两种修复都要连着两次探针都这么说（F-160），第二次等得更久，
                // 把「挤」从「坏」里分出去（F-170）；修复的次数用完了客体还说
                // 不通，就收闸（F-159）。材料重推不占次数（F-166）。
                // 只影响呈现与自愈，不参与授权。锁序：绝不持有 probe 再取
                // inner（serve 路径是 inner → probe）。
                if open {
                    let epoch = lock_or_recover(&watchdog.inner).epoch;
                    let (material_ready, transport_ready, on_vsock) = watchdog.host_facts();
                    let tick = {
                        let mut probe = lock_or_recover(&watchdog.probe);
                        probe.tick(epoch, material_ready && transport_ready, Instant::now())
                    };
                    {
                        let mut inner = lock_or_recover(&watchdog.inner);
                        // 这份快照所属的授权还开着，它说的才算数（F-168）：看门狗
                        // 取快照到这里之间，serve 线程可能已经收了闸（租期、硬上
                        // 限、用户的关闭指令），甚至已经为新的授权重新开过。旧授
                        // 权的修复动不了新授权的世界，旧授权的「修不好」更收不了
                        // 新授权的闸：都不做，留给下一个 tick。
                        if !inner.open_under(epoch) {
                            continue;
                        }
                        if let Some(verdict) = tick.judged {
                            *inner
                                .counts
                                .entry(verdict.count_key().to_owned())
                                .or_default() += 1;
                        }
                        for (done, key) in [
                            (tick.restart, "wire_heal_restart"),
                            (tick.retunnel, "wire_heal_retunnel"),
                            (tick.repush, "wire_heal_repush"),
                        ] {
                            if done {
                                *inner.counts.entry(key.to_owned()).or_default() += 1;
                            }
                        }
                        // 修复用完了，客体还是说不通：收闸，把「重新联网」交
                        // 到用户手上，而不是开着闸挂到硬上限。上面刚在锁里复核
                        // 过，这份快照说的就是此刻开着的这一次授权。
                        if tick.give_up {
                            // 花在哪一种修法上，就照那一种说（F-177）：出口核心每重起一次
                            // 路由仍然缺失，这不是网络的问题，别让业主去「重新联网」。
                            let reason = if tick.fault == Some(Fault::Route) {
                                WIRE_GIVE_UP_CORE
                            } else {
                                WIRE_GIVE_UP
                            };
                            watchdog.close_with(&mut inner, reason);
                            *inner.counts.entry("wire_give_up".to_owned()).or_default() += 1;
                        }
                    }
                    if tick.give_up {
                        // 闸已经收了：这一次 tick 不再对客体做任何事。
                        continue;
                    }
                    // vsock 形态下通路的宿主这一头是桥，不是 ssh：重新拉起通路的
                    // 办法是放下桥（上面下一个 tick 见桥不在就重新起），再把材料
                    // 推一遍——客体那一头的转发器随材料重推重起（F-171）。
                    let repush = tick.repush || (tick.retunnel && on_vsock);
                    if repush {
                        // 撤掉「已同步」标记：上面的下发逻辑会重新推材料，
                        // 客体的 path 单元随之把核心带起来。
                        let marker = Path::new(&watchdog.record_path)
                            .parent()
                            .map(|p| p.join(".wire-synced"));
                        if let Some(marker) = marker {
                            let _ = std::fs::remove_file(marker);
                        }
                        wire_sync_ticks = 19;
                    }
                    if tick.retunnel {
                        if on_vsock {
                            lock_or_recover(&watchdog.vbridge).take();
                        } else {
                            // 只结束 pid 文件证明是我们的那一个进程，当场结束、不等
                            // 它退：看门狗不为任何东西停住（F-146）。上面每个 tick
                            // 的 ensure 下一次见到 pid 文件不在，就重新拉起。
                            creance_vm::tunnel::stop_now(&watchdog.profile_dir);
                        }
                    }
                    if tick.restart || tick.launch {
                        let weak = Arc::downgrade(&watchdog);
                        let guest = lock_or_recover(&watchdog.guest).clone();
                        if tick.restart {
                            let (weak, guest) = (weak.clone(), guest.clone());
                            std::thread::spawn(move || {
                                // The gate may be gone by the time this runs.
                                if weak.upgrade().is_some() {
                                    let _ = guest.restart_egress_core(RESTART_BUDGET);
                                }
                            });
                        }
                        if tick.launch {
                            std::thread::spawn(move || {
                                let Some(g) = weak.upgrade() else {
                                    return;
                                };
                                let verdict = guest
                                    .probe(
                                        tick.confirming,
                                        if tick.confirming {
                                            CONFIRM_BUDGET
                                        } else {
                                            PROBE_BUDGET
                                        },
                                    )
                                    .map(|out| parse_verdict(&out))
                                    .unwrap_or(GuestVerdict::Unreachable);
                                // Tagged with the epoch the probe was LAUNCHED
                                // under. The guard is bound and dropped here,
                                // before `g`: a tail-expression temporary
                                // would outlive the last reference to the gate.
                                let mut probe = lock_or_recover(&g.probe);
                                probe.land(Observed { epoch, verdict });
                                drop(probe);
                            });
                        }
                    }
                }
                // 出口证据采样（0.6.6 后半）：Open 态下周期性经托管核心
                // 抓 trace——国别与授权时观测漂移（节点被换/订阅重路由）
                // → 熔断关闸。采样在独立线程，10s 预算，不阻塞熔断与租期
                // 判定；失败只计数，上游抖动不定罪。授权时无国别基线
                // （旧报告/无观测）则跳过。
                if open {
                    let mut ev = lock_or_recover(&watchdog.evidence);
                    ev.ticks = ev.ticks.saturating_add(1);
                    if let Some(sampled) = ev.result.take() {
                        if ev.in_flight == Some(sampled.epoch) {
                            ev.in_flight = None;
                        }
                        let mut inner = lock_or_recover(&watchdog.inner);
                        // The tag is the launch-time authorization. A sample
                        // launched under an earlier epoch is not evidence
                        // about this one: it must neither renew (or convict)
                        // it, and it leaves the streak alone.
                        match sampled.outcome {
                            Ok((cfg, sample, corroborated)) if sampled.epoch == inner.epoch => {
                                // A successful sample from a different applied
                                // route cannot extend this authorization.
                                let authorized = &inner.recorded;
                                if cfg.proxy_revision != authorized.proxy_revision
                                    || cfg.proxy_url != authorized.proxy_url
                                {
                                    inner.close("代理节点已变更，等待重新检查");
                                    continue;
                                }
                                // Policy for renewal is the AUTHORIZED snapshot,
                                // not whatever the config file says now; a
                                // widened config must not widen an open gate.
                                if let Some(reason) =
                                    evidence_verdict(authorized, inner.report.as_ref(), &sample)
                                {
                                    inner.close(&reason);
                                } else {
                                    // 续约是挣来的：连续两个样本通过完整
                                    // verdict 才重置租期。单次采样不足，
                                    // 采样失败也不续约——租期耗尽照样收闸。
                                    // 连续计数只认本代授权的样本。
                                    if ev.streak_epoch != inner.epoch {
                                        ev.streak = 0;
                                        ev.streak_epoch = inner.epoch;
                                    }
                                    ev.streak = ev.streak.saturating_add(1);
                                    if ev.streak >= 2 {
                                        inner.lease_started_at = Some(Instant::now());
                                    }
                                    let base_ip = inner
                                        .report
                                        .as_ref()
                                        .and_then(|r| r.checks.get("exit_ip"))
                                        .cloned()
                                        .unwrap_or_default();
                                    if !base_ip.is_empty() && sample.ip != base_ip {
                                        *inner
                                            .counts
                                            .entry("exit_ip_drift".to_owned())
                                            .or_default() += 1;
                                    }
                                    // F-038 narrowing in the verdict path:
                                    // the grant-time baseline corroborated
                                    // but the live sample does not — the
                                    // second source going silent (or
                                    // starting to disagree) is counted,
                                    // never convicted: ipinfo availability
                                    // is not evidence of laundering.
                                    let base_corrob = inner
                                        .report
                                        .as_ref()
                                        .and_then(|r| r.checks.get("exit_corroborated"))
                                        .map(String::as_str)
                                        .unwrap_or_default();
                                    if base_corrob == "yes" && !corroborated {
                                        *inner
                                            .counts
                                            .entry("exit_corrob_lost".to_owned())
                                            .or_default() += 1;
                                    }
                                }
                            }
                            Err(_) if sampled.epoch == inner.epoch => {
                                ev.streak = 0;
                                *inner
                                    .counts
                                    .entry("exit_sample_failed".to_owned())
                                    .or_default() += 1;
                            }
                            // 迟到的旧代际采样——通过、漂移或失败——只计数，不入判。
                            _ => {
                                *inner
                                    .counts
                                    .entry("exit_sample_stale".to_owned())
                                    .or_default() += 1;
                            }
                        }
                    }
                    // 同一把锁里取发射代际和基线：两者属于同一份授权快照。
                    let (epoch, has_baseline) = {
                        let inner = lock_or_recover(&watchdog.inner);
                        (
                            inner.epoch,
                            inner
                                .report
                                .as_ref()
                                .and_then(|r| r.checks.get("exit_country"))
                                .map(|c| !c.is_empty())
                                .unwrap_or(false),
                        )
                    };
                    if ev.ticks >= EVIDENCE_EVERY_TICKS
                        && ev.in_flight != Some(epoch)
                        && has_baseline
                    {
                        ev.ticks = 0;
                        ev.in_flight = Some(epoch);
                        drop(ev);
                        let weak = Arc::downgrade(&watchdog);
                        std::thread::spawn(move || {
                            if let Some(g) = weak.upgrade() {
                                let outcome = config::load(&g.config_path).and_then(|cfg| {
                                    cfg.resolved_proxy_url()
                                        .and_then(|u| {
                                            creance_net::egress::Egress::new(&u, &cfg.dns_url)
                                        })
                                        .and_then(|e| {
                                            creance_net::trace::sample_pair(
                                                &e,
                                                Instant::now() + Duration::from_secs(10),
                                            )
                                        })
                                        .map(|(sample, corroborated)| (cfg, sample, corroborated))
                                });
                                let mut ev = lock_or_recover(&g.evidence);
                                // 结果带着发射代际落地；上一代遗留的采样线程
                                // 不得顶掉新一代已落地的结果。
                                if ev
                                    .result
                                    .as_ref()
                                    .is_none_or(|landed| landed.epoch <= epoch)
                                {
                                    ev.result = Some(SampledExit { epoch, outcome });
                                }
                            }
                        });
                    }
                }
            }
        });

        // The accept loops also hold only a Weak: they exit when the gate
        // is dropped or shut down; the unix loop owns socket-file cleanup.
        let accept_sock = socket.clone();
        let accept_dir = sock_dir.to_string_lossy().into_owned();
        let server = Arc::downgrade(&gate);
        std::thread::spawn(move || {
            loop {
                let Some(server) = server.upgrade() else {
                    break;
                };
                if server.shutdown.load(Ordering::Relaxed) {
                    break;
                }
                // Accept on the listener the Gate still owns; taking it in
                // shutdown() drops the fd and unblocks us with an error.
                let accepted = {
                    let guard = lock_or_recover(&server.listener);
                    match guard.as_ref() {
                        Some(listener) => listener.accept().map(|(s, _)| s),
                        None => Err(std::io::Error::other("gate closed")),
                    }
                };
                match accepted {
                    Ok(stream) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                        let server = server.clone();
                        std::thread::spawn(move || server.handle(stream, false));
                    }
                    Err(_) => {
                        if server.shutdown.load(Ordering::Relaxed) {
                            break;
                        }
                        // Transient accept errors (EMFILE, ECONNABORTED):
                        // back off instead of spinning.
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
                drop(server);
            }
            let _ = std::fs::remove_file(&accept_sock);
            let _ = std::fs::remove_dir(&accept_dir);
        });
        // TCP bridge accept loop — same protocol, same auth, different
        // transport (the guest reaches it over ssh -R).
        let server = Arc::downgrade(&gate);
        std::thread::spawn(move || {
            loop {
                let Some(server) = server.upgrade() else {
                    break;
                };
                if server.shutdown.load(Ordering::Relaxed) {
                    break;
                }
                let accepted = {
                    let guard = lock_or_recover(&server.tcp_listener);
                    match guard.as_ref() {
                        Some(listener) => listener.accept().map(|(s, _)| s),
                        None => Err(std::io::Error::other("gate closed")),
                    }
                };
                match accepted {
                    Ok(stream) => {
                        let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                        let _ = stream.set_write_timeout(Some(Duration::from_secs(5)));
                        let server = server.clone();
                        std::thread::spawn(move || server.handle(stream, true));
                    }
                    Err(_) => {
                        if server.shutdown.load(Ordering::Relaxed) {
                            break;
                        }
                        std::thread::sleep(Duration::from_millis(50));
                    }
                }
                drop(server);
            }
        });
        Ok(GateHandle {
            gate,
            record,
            instance_dir: instance_dir.to_owned(),
            owns_record: AtomicBool::new(true),
        })
    }

    /// Stops the server loop and closes the listening socket. The accept
    /// thread removes the socket directory on its way out.
    pub fn shutdown(&self) {
        self.shutdown.store(true, Ordering::Relaxed);
        // Dropping our listener fd alone leaves the accept thread's view
        // open (fds are references); a self-connect wakes it so it observes
        // the flag and exits.
        if let Ok(mut guard) = self.listener.try_lock() {
            *guard = None;
        }
        if let Ok(mut guard) = self.tcp_listener.try_lock() {
            *guard = None;
        }
        let _ = std::os::unix::net::UnixStream::connect(&self.socket_path);
        let _ = std::net::TcpStream::connect((std::net::Ipv4Addr::LOCALHOST, self.tcp_port));
    }

    /// The current status snapshot.
    pub fn status(&self) -> GateStatus {
        let inner = self.inner.lock().unwrap_or_else(|e| e.into_inner());
        let status = inner.status(&self.run_id);
        drop(inner);
        self.attach_wire(status)
    }

    /// Revoke locally even when ownership is uncertain. Under the same
    /// lock used to publish a successor, cut only a proven same-run wire
    /// using startup values. A busy lock is retried on the next tick.
    fn cut_unverified_wire(&self) {
        self.close_locked("闸门记录无法核验，外网保持关闭");
        let record = Path::new(&self.record_path);
        if let Some(dir) = record.parent().and_then(Path::to_str)
            && let Ok(_lock) = daemon::try_record_lock(dir)
            && GateClient::names_run_for_cleanup(record, &self.run_id)
        {
            daemon::cut_wire(
                &self.profile_dir,
                &self.instance,
                self.proxy_port,
                self.tcp_port,
            );
            lock_or_recover(&self.vbridge).take();
            lock_or_recover(&self.cbridge).take();
        }
    }

    /// Host control must name the complete record this process published.
    /// Keep wire ownership separate: a damaged field in our own run must
    /// not stop the watchdog from cutting its tunnel.
    pub(super) fn binding_matches(&self) -> bool {
        daemon::selected_config(&self.profile_dir, &self.config_path)
            .is_ok_and(|p| p == self.config_path)
            && GateClient::read_record(Path::new(&self.record_path)).is_ok_and(|record| {
                record.run_id == self.run_id
                    && record.config_id == daemon::config_id(&self.config_path)
                    && record.proxy_port == self.proxy_port
                    && record.tcp_port == self.tcp_port
                    && record.socket == self.socket_path
                    && constant_time_eq(record.token.as_bytes(), self.token.as_bytes())
            })
    }

    /// Serves one request. `guest` callers (the TCP bridge) may only
    /// read status and invoke plugins — check/grant/close stay unix-only
    /// so the guest bearer can never drive the gate open itself.
    fn handle<S: std::io::Read + std::io::Write>(&self, stream: S, guest: bool) {
        let (head, mut stream) = match creance_net::wire::read_header_block(stream, 16 << 10) {
            Ok((h, r)) if !h.is_empty() => (h, r),
            _ => return,
        };
        let (request_line, fields) = creance_net::wire::parse_header_block(&head);
        let mut parts = request_line.split_whitespace();
        let method = parts.next().unwrap_or_default().to_owned();
        let path = parts.next().unwrap_or_default().to_owned();
        // FINDING-006: invalid or repeated Content-Length is an ambiguity
        // smuggling vector — refuse it.
        let body_len = match creance_net::wire::strict_content_length(&fields) {
            Ok(Some(n)) => n,
            Ok(None) => 0,
            Err(_) => {
                let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
                return;
            }
        };
        let mut bearer = String::new();
        let mut host = String::new();
        let mut origin_present = false;
        for (k, v) in &fields {
            if k.eq_ignore_ascii_case("authorization") {
                bearer = v.strip_prefix("Bearer ").unwrap_or_default().to_owned();
            } else if k.eq_ignore_ascii_case("host") {
                host = v.clone();
            } else if k.eq_ignore_ascii_case("origin") {
                origin_present = true;
            }
        }
        // Host must be the private name, Origin must be absent, and the
        // bearer must match the record's token.
        if host != "gate"
            || origin_present
            || !constant_time_eq(bearer.as_bytes(), self.token.as_bytes())
        {
            let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        if body_len > 64 << 10 {
            let _ = stream.write_all(b"HTTP/1.1 400 Bad Request\r\nContent-Length: 0\r\n\r\n");
            return;
        }
        let mut body = vec![0u8; body_len];
        if body_len > 0 && stream.read_exact(&mut body).is_err() {
            return;
        }
        if guest && !(method == "GET" && path == "/status") {
            let allowed = method == "POST"
                && path == "/control"
                && serde_json::from_slice::<GateCommand>(&body)
                    .map(|c| c.action == "plugin")
                    .unwrap_or(false);
            if !allowed {
                let _ = stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 0\r\n\r\n");
                return;
            }
        }
        let response = match (method.as_str(), path.as_str()) {
            ("GET", "/status") => {
                let status = status_json(&self.status());
                (200, status)
            }
            ("GET", "/binding") if !guest && self.binding_matches() => {
                (200, status_json(&self.status()))
            }
            ("POST", "/control") => self.control(&body),
            _ => (404, error_json("not found")),
        };
        let _ = stream.write_all(
            format!(
                "HTTP/1.1 {} {}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                response.0,
                reason(response.0),
                response.1.len()
            )
            .as_bytes(),
        );
        let _ = stream.write_all(&response.1);
    }

    fn control(&self, body: &[u8]) -> (u16, Vec<u8>) {
        let command: GateCommand = match serde_json::from_slice(body) {
            Ok(c) => c,
            Err(e) => return (400, error_json(&format!("invalid command: {e}"))),
        };
        // F-BOOTSTRAP: revocation must work even while a writer holds the
        // store lock, the config is unavailable or recovery is pending.
        if command.action == "close" {
            let mut inner = lock_or_recover(&self.inner);
            self.close_with(
                &mut inner,
                if command.reason.is_empty() {
                    "收到关闭指令，外网保持关闭"
                } else {
                    &command.reason
                },
            );
            return (
                200,
                status_json(&self.attach_wire(inner.status(&self.run_id))),
            );
        }
        if !self.binding_matches() {
            return self.reject_control("守护进程记录不匹配，外网保持关闭");
        }
        // 插件调用=微型 gate-open：白名单+批条纪律（plugin.rs），属宿主侧
        // 操作，不做出口动作——放在 applied-proxy 复检之前，也不触碰闸态。
        if command.action == "plugin" {
            let Ok(config) = config::load(&self.config_path) else {
                return self.reject_control("配置读取失败，外网保持关闭");
            };
            let configured =
                !(config.approval_bot_token.is_empty() && config.approval_chat_id.is_empty());
            return match crate::gate::plugin::call(
                &self.profile_dir,
                configured,
                &command.plugin,
                &command.args,
            ) {
                Ok(v) => (
                    200,
                    serde_json::to_vec(&v).unwrap_or_else(|_| b"{}".to_vec()),
                ),
                Err(e) => (403, error_json(&e)),
            };
        }
        // One applied snapshot from validation through admission. The
        // caller may hold the gate record lock while a writer holding the
        // store lock needs that record to revoke access. Never wait here.
        creance_proxy::try_with_store_lock(&self.profile_dir, || {
            if !self.binding_matches() {
                return Err("守护进程记录不匹配，外网保持关闭".into());
            }
            let config =
                config::load(&self.config_path).map_err(|_| "配置读取失败，外网保持关闭")?;
            let endpoint = config
                .resolved_proxy_url()
                .map_err(|_| "代理地址不可用，外网保持关闭")?;
            let store =
                creance_proxy::applied(&self.profile_dir, &endpoint, &config.proxy_revision)
                    .map_err(|_| "代理节点未应用，外网保持关闭")?;
            if store.port != self.proxy_port {
                return Err("代理端口已变化，需要重启环境，外网保持关闭".into());
            }
            Ok(self.applied_control(command, config))
        })
        .unwrap_or_else(|message| self.reject_control(&message))
    }

    fn reject_control(&self, message: &str) -> (u16, Vec<u8>) {
        self.close_locked(message);
        (409, error_json(message))
    }

    fn applied_control(&self, mut command: GateCommand, config: Config) -> (u16, Vec<u8>) {
        let mut inner = lock_or_recover(&self.inner);
        // A newly consistent pair on disk does not carry the old grant.
        // Adoption closes a check window, so both ends of a grant must
        // still match the same in-memory configuration.
        if matches!(command.action.as_str(), "check" | "grant") && inner.recorded != config {
            let reason = "代理或环境配置已变化，请重新同步并检查，外网保持关闭";
            self.close_with(&mut inner, reason);
            return (409, error_json(reason));
        }
        match command.action.as_str() {
            "check" => {
                inner.state = GateState::Checking;
                inner.reason.clear();
                inner.opened_at = Some(Instant::now());
                inner.lease_started_at = Some(Instant::now());
                inner.authorized_at = None;
                inner.lease = CHECK_LEASE;
                // FINDING-008: the check window gets an id; a grant must
                // carry it back, tying the report to this window (Go's
                // CheckID binding).
                inner.check_id = creance_vm::token()[..16].to_owned();
                (
                    200,
                    status_json(&self.attach_wire(inner.status(&self.run_id))),
                )
            }
            "fault" => {
                // Fault injection only stands during checking; it closes the gate.
                self.close_with(&mut inner, "注入故障演练，外网保持关闭");
                (
                    200,
                    status_json(&self.attach_wire(inner.status(&self.run_id))),
                )
            }
            "grant" => {
                // FINDING-008: Go only grants from the Checking state with
                // the report bound to the open check window. F-036 adds
                // the run binding: the report must name THIS gate's run
                // and be minted inside the check window, and the inner
                // report id must match the outer one (they used to be
                // checked asymmetrically).
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                let window = CHECK_LEASE.as_secs();
                let bound = |report: &SafetyReport| {
                    report.run_id == self.run_id
                        && report.created_at <= now
                        && now - report.created_at <= window
                };
                if inner.state != GateState::Checking {
                    (409, error_json("仅在检测进行中可以授权开放，外网保持关闭"))
                } else if command.report_id != inner.check_id || inner.check_id.is_empty() {
                    self.close_with(&mut inner, "授权与当前检测窗口不匹配，外网保持关闭");
                    (409, error_json("授权与当前检测窗口不匹配，外网保持关闭"))
                } else {
                    match command.report.take() {
                        Some(report)
                            if report.authorizes()
                                && report.report_id == command.report_id
                                && bound(&report) =>
                        {
                            inner.state = GateState::Open;
                            inner.reason.clear();
                            inner.opened_at = Some(Instant::now());
                            inner.lease_started_at = Some(Instant::now());
                            inner.authorized_at = Some(Instant::now());
                            inner.lease = OPEN_LEASE;
                            inner.report = Some(report);
                            (
                                200,
                                status_json(&self.attach_wire(inner.status(&self.run_id))),
                            )
                        }
                        _ => (409, error_json("安全报告缺失必需的通过项，外网保持关闭")),
                    }
                }
            }
            "proxy-revision" => match self.adopt_applied_config(&mut inner, config) {
                Ok(()) => (
                    200,
                    status_json(&self.attach_wire(inner.status(&self.run_id))),
                ),
                Err(message) => {
                    self.close_with(&mut inner, message);
                    (409, error_json(message))
                }
            },
            _ => (400, error_json("unknown action")),
        }
    }

    /// F-036/F-041. A sync can rotate the applied revision and complete
    /// an exit binding. Only the first selection can replace a placeholder
    /// endpoint, and the applied port has already been checked above.
    fn adopt_applied_config(
        &self,
        inner: &mut GateInner,
        config: Config,
    ) -> Result<(), &'static str> {
        const RESTART: &str = "出口地址或环境设置变化需要重启环境";
        let old = &inner.recorded;
        if old == &config {
            return Ok(());
        }
        let binding_completed =
            old.exit_policy.needs_binding() && !config.exit_policy.needs_binding();
        if (old.proxy_revision == config.proxy_revision && !binding_completed)
            || !exit_policy_only_completed(&old.exit_policy, &config.exit_policy)
        {
            return Err(RESTART);
        }
        let mut allowed = old.clone();
        if old.proxy_revision.is_empty() {
            allowed.proxy_url.clone_from(&config.proxy_url);
        }
        allowed.proxy_revision.clone_from(&config.proxy_revision);
        allowed.exit_policy.clone_from(&config.exit_policy);
        if allowed != config {
            return Err(RESTART);
        }

        // Revoke before publication. A failed write must leave the old
        // snapshot in memory so a retry cannot succeed as a no-op.
        self.close_with(inner, "代理节点已变更，等待重新检查");
        let dir = Path::new(&self.record_path)
            .parent()
            .and_then(Path::to_str)
            .ok_or(RESTART)?;
        creance_vm::running::record_running(dir, &config)
            .map_err(|_| "无法更新运行记录，外网保持关闭，请核对目录后重新同步")?;
        inner.recorded = config;
        Ok(())
    }
}

/// True when `new` only fills fields `old` left empty (same mode/scope);
/// any bound value that changed means the anchor moved — a restart.
fn exit_policy_only_completed(
    old: &crate::exit_policy::Policy,
    new: &crate::exit_policy::Policy,
) -> bool {
    let old = old.normalized();
    let new = new.normalized();
    if old.mode != new.mode || old.scope != new.scope {
        return false;
    }
    let completed = |o: &str, n: &str| o.is_empty() || o == n;
    completed(&old.ip, &new.ip)
        && completed(&old.country_code, &new.country_code)
        && completed(&old.region, &new.region)
        && completed(&old.city, &new.city)
}
