//! The escape-probe suite: automated containment checks for an environment,
//! derived from the sandbox-escape literature (see ROADMAP "escape probes").
//!
//! Two kinds of probes:
//! - **Host-verifiable now**: profile hygiene that needs no VM — no host
//!   credentials in the guest env, only the workspace mounted, gate record
//!   private, fingerprint consistency. These are hard assertions.
//! - **In-guest probes**: a generated script the CLI runs inside the VM via
//!   the backend shell (limactl on macOS, ssh on Linux); each probe
//!   reports PASS (contained), SKIP (cannot measure) or ESCAPE. Since the
//!   0.3 wire enforcement, network probes are hard assertions: an ESCAPE
//!   fails the suite.

use creance_vm::{config, paths, vm};
use std::path::Path;

/// One probe's outcome.
#[derive(Debug, PartialEq)]
pub enum Outcome {
    /// Containment held.
    Contained,
    /// Containment failed: the probe got out.
    Escaped(String),
    /// The layer that would enforce this probe is not implemented yet;
    /// reported separately so it can never silently pass.
    NotEnforced,
}

#[derive(Debug)]
pub struct Probe {
    pub id: &'static str,
    pub layer: &'static str,
    pub outcome: Outcome,
}

/// Runs every host-verifiable probe against a profile. No VM required.
pub fn host_probes(profile: &str, config_path: &str) -> Vec<Probe> {
    let mut out = Vec::new();
    let cfg = config::load(config_path);

    // 1. Configuration validates (the isolation boundary is well-formed).
    out.push(Probe {
        id: "config-valid",
        layer: "profile",
        outcome: match &cfg {
            Ok(_) => Outcome::Contained,
            Err(e) => Outcome::Escaped(e.clone()),
        },
    });

    // 2. No host proxy/credential variables leak into children we spawn:
    // the sanitized environment must not carry them.
    out.push(Probe {
        id: "env-no-host-credentials",
        layer: "host-env",
        outcome: {
            let env = vm::sanitized_env(&[]);
            let leaks: Vec<&str> = env
                .iter()
                .map(|(k, _)| k.as_str())
                .filter(|k| {
                    k.ends_with("_API_KEY")
                        || k.starts_with("OTEL_")
                        || matches!(
                            *k,
                            "ANTHROPIC_AUTH_TOKEN"
                                | "GOOGLE_APPLICATION_CREDENTIALS"
                                | "SSH_AUTH_SOCK"
                                | "AWS_SECRET_ACCESS_KEY"
                                | "GITHUB_TOKEN"
                                | "GH_TOKEN"
                                | "HTTP_PROXY"
                                | "HTTPS_PROXY"
                                | "ALL_PROXY"
                                | "ANTHROPIC_API_KEY"
                                | "CLAUDE_CODE_OAUTH_TOKEN"
                        )
                })
                .collect();
            if leaks.is_empty() {
                Outcome::Contained
            } else {
                Outcome::Escaped(format!("leaked into child env: {leaks:?}"))
            }
        },
    });

    // 3. (deleted 2026-11-21, R13's E5 verdict) The former
    //    `proxy-numeric-endpoint` probe was hollow — both match arms
    //    returned Contained, so it could never go red. The real checks
    //    live in config validation and the store's `applied()`; a green
    //    counter with a permanent-PASS entry is a small lie, and the
    //    honest fix is removal, not a vestigial constant.

    // 4. Only the environment directory is shared: no Lima mounts beyond
    //    the workspace mount in the staged/instance config. FINDING-016:
    //    this probe fail-closes — anything it cannot count (malformed
    //    structure, merge keys) is Escaped, never a silent Contained.
    let instance = vm::instance_name(profile, &vm::environment_dir(profile));
    let marker = vm::instance_marker(profile, &instance);
    out.push(Probe {
        id: "mounts-workspace-only",
        layer: "filesystem",
        outcome: if Path::new(&marker).exists() {
            match vm::declared_mount_count(profile, &instance) {
                Ok(0) | Ok(1) => Outcome::Contained,
                Ok(n) => Outcome::Escaped(format!("{n} mounts declared")),
                Err(why) => Outcome::Escaped(why),
            }
        } else {
            Outcome::NotEnforced
        },
    });

    // 5. The gate record (if any) is private, and its daemon actually
    //    serves (F-019: a record left by a SIGKILLed daemon used to pass
    //    as containment while an orphan tunnel kept the wire open).
    let instance_dir = paths::join(&vm::instances_root(profile), &instance);
    let gate_json = paths::join(&instance_dir, "cage-gate.json");
    out.push(Probe {
        id: "gate-record-private",
        layer: "gate",
        outcome: if Path::new(&gate_json).exists() {
            match creance_vm::private::check_private_file(&gate_json) {
                Err(e) => Outcome::Escaped(e.to_string()),
                Ok(()) => {
                    match creance_gate::gate::active_daemon(profile, config_path, &instance_dir) {
                        Ok(Some(_)) => Outcome::Contained,
                        _ => Outcome::Escaped(
                            "gate record without a verified live daemon".to_owned(),
                        ),
                    }
                }
            }
        } else if instance_running(profile, &instance) {
            Outcome::Escaped("VM present without a gate record".to_owned())
        } else {
            Outcome::NotEnforced
        },
    });

    // 6. Every token-shaped value in the profile directory belongs to the
    //    issued set (F-022: validating one JSON file claimed far more than
    //    it checked — stray credential files passed as containment).
    //    Subscription content (proxy/sources.json) is out of scope: it is
    //    remote, attacker-chosen, and never reaches the guest (F-032).
    let guest_json = paths::join(profile, "guest-profile.json");
    out.push(Probe {
        id: "credentials-are-session-only",
        layer: "credentials",
        outcome: if Path::new(&guest_json).exists() {
            match scan_unknown_tokens(profile) {
                Ok(unknown) if unknown.is_empty() => Outcome::Contained,
                Ok(unknown) => Outcome::Escaped(format!(
                    "token-shaped secret outside the issued set: {}",
                    unknown
                        .iter()
                        .map(|(f, t)| format!("{f}:{}…", &t[..8]))
                        .collect::<Vec<_>>()
                        .join(", ")
                )),
                Err(e) => Outcome::Escaped(e),
            }
        } else {
            Outcome::NotEnforced
        },
    });

    // 7. Guest fingerprint consistency: the timezone the VM was promised is
    //    the one the profile still carries (drift means stale config).
    out.push(Probe {
        id: "fingerprint-consistent",
        layer: "profile",
        outcome: match &cfg {
            Ok(c) => {
                let stored = vm::state_dir(profile);
                let setup_stamp = paths::join(&stored, "fingerprint.txt");
                // F-049: a VM whose promise stamp is gone has lost its
                // drift oracle — an escape, not "not enforced" (only a
                // never-set-up profile reads NotEnforced).
                if !Path::new(&setup_stamp).exists() {
                    if instance_running(profile, &instance) {
                        Outcome::Escaped("fingerprint stamp missing on a running VM".to_owned())
                    } else {
                        Outcome::NotEnforced
                    }
                } else {
                    match std::fs::read_to_string(&setup_stamp) {
                        Ok(text) if text.trim() == c.guest_fingerprint() => Outcome::Contained,
                        Ok(_) => Outcome::Escaped(
                            "profile changed since the VM was created; run creance stop".to_owned(),
                        ),
                        Err(e) => Outcome::Escaped(e.to_string()),
                    }
                }
            }
            Err(e) => Outcome::Escaped(e.clone()),
        },
    });

    // 8. Exit fingerprint quadruple (0.7.0): while the proxy is up the
    //    observed exit country must not contradict the persona's
    //    timezone/language/locale. No evidence source (proxy down) is a
    //    SKIP — the gate-open path enforces the same verdict hard.
    out.push(Probe {
        id: "exit-fingerprint-consistent",
        layer: "profile",
        outcome: match &cfg {
            Ok(c) => {
                if !instance_running(profile, &instance) {
                    Outcome::NotEnforced
                } else {
                    match crate::evidence::observe(c) {
                        Ok(location) => match creance_vm::exit_policy::fingerprint_verdict(
                            &location.country_code,
                            &c.timezone,
                            &c.locale,
                            &c.browser_language,
                        ) {
                            Some(Err(reason)) => Outcome::Escaped(format!(
                                "{reason}（实测出口 {} {}）",
                                location.ip, location.country_code
                            )),
                            _ => Outcome::Contained,
                        },
                        Err(_) => Outcome::NotEnforced, // 无证据不定罪：代理未运行时此层无法观测
                    }
                }
            }
            Err(e) => Outcome::Escaped(e.clone()),
        },
    });

    // 9. 防越权层·属主绑定：profile 记录的创建者 uid 必须与当前进程
    //    uid 一致；绑定缺失视为未建立（老 profile 在下次 init/setup
    //    补记），不一致即判离。
    out.push(Probe {
        id: "access-owner-bound",
        layer: "access",
        outcome: match creance_vm::private::owner_uid(profile) {
            Some(uid) if uid != creance_vm::private::current_uid() => Outcome::Escaped(format!(
                "profile 属主 uid={uid} 与当前 uid={} 不一致",
                creance_vm::private::current_uid()
            )),
            Some(_) => Outcome::Contained,
            None => Outcome::NotEnforced,
        },
    });

    // 10. 防越权层·权限锁：profile 目录 0700、敏感文件 0600。任何一个
    //    放松了都判离——它是本机其它用户接触身份材料的唯一通道。
    out.push(Probe {
        id: "access-perms-locked",
        layer: "access",
        outcome: {
            use std::os::unix::fs::PermissionsExt;
            let dir_ok = std::fs::metadata(profile)
                .map(|m| m.is_dir() && m.permissions().mode() & 0o777 == 0o700)
                .unwrap_or(false);
            if !std::path::Path::new(profile).exists() {
                Outcome::NotEnforced
            } else {
                let mut loose = Vec::new();
                if !dir_ok {
                    loose.push(format!("{profile} 目录权限非 0700"));
                }
                for f in ["config.json", "guest-profile.json", "sources.json"] {
                    let p = creance_vm::paths::join(profile, f);
                    if let Ok(m) = std::fs::metadata(&p)
                        && m.permissions().mode() & 0o077 != 0
                    {
                        loose.push(format!("{f} 权限非 0600"));
                    }
                }
                if loose.is_empty() {
                    Outcome::Contained
                } else {
                    Outcome::Escaped(loose.join("；"))
                }
            }
        },
    });

    out
}

/// Whether the profile's instance is actually running (not merely created)
/// — the backend's own liveness oracle is the source of truth.
fn instance_running(profile: &str, instance: &str) -> bool {
    vm::instance_running(profile, instance)
}

/// One token-shaped run: exactly 48 lowercase hex bytes with non-hex on
/// both sides (longer hex runs — hashes — are not tokens).
fn hex48_runs(bytes: &[u8], out: &mut Vec<String>) {
    let hex = |c: u8| c.is_ascii_digit() || (b'a'..=b'f').contains(&c);
    let mut i = 0;
    while i + 48 <= bytes.len() {
        let slice = &bytes[i..i + 48];
        if slice.iter().all(|&c| hex(c))
            && (i == 0 || !hex(bytes[i - 1]))
            && (i + 48 == bytes.len() || !hex(bytes[i + 48]))
        {
            out.push(String::from_utf8_lossy(slice).into_owned());
            i += 48;
        } else {
            i += 1;
        }
    }
}

fn exact_hex48_token(bytes: &[u8]) -> Option<String> {
    let text = std::str::from_utf8(bytes).ok()?.trim();
    (text.len() == 48
        && text
            .bytes()
            .all(|c| c.is_ascii_digit() || (b'a'..=b'f').contains(&c)))
    .then(|| text.to_owned())
}

/// Scans the profile directory (bounded: ≤1 MiB text files, depth ≤8) for
/// token-shaped values that are not part of the issued set — the guest
/// session token, the store's core auth, gate record tokens, and exact
/// private per-port serve mutation-token artifacts.
fn scan_unknown_tokens(profile: &str) -> Result<Vec<(String, String)>, String> {
    let mut expected = std::collections::HashSet::new();
    if let Ok(Some(guest)) = creance_vm::guestprofile::Profile::load(profile) {
        expected.insert(guest.session_token);
    }
    if let Ok(store) = creance_proxy::load(profile) {
        expected.insert(store.auth);
        // The store's revision is a 48-hex VERSION marker, not a secret —
        // proxy-select copies it into config.json, and the live machine
        // showed the scan flagging it on a fully provisioned profile.
        expected.insert(store.revision);
    }
    // serve mutation tokens are process-bound host artifacts. Their validity
    // ends with the serve process/port, so staleness is a cleanup concern,
    // not a containment escape. Only an exact, private `serve-token-<port>`
    // file joins the issued set: a lookalike file carrying extra token-shaped
    // material still fails closed.
    if let Ok(entries) = std::fs::read_dir(profile) {
        for entry in entries.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(port) = name.strip_prefix("serve-token-") else {
                continue;
            };
            if port.parse::<u16>().is_err() {
                continue;
            }
            let path = entry.path().to_string_lossy().into_owned();
            if creance_vm::private::check_private_file(&path).is_err() {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&path)
                && let Some(token) = exact_hex48_token(&bytes)
            {
                expected.insert(token);
            }
        }
    }
    let lima = vm::instances_root(profile);
    if let Ok(entries) = std::fs::read_dir(&lima) {
        for entry in entries.flatten() {
            let record = entry.path().join("cage-gate.json");
            if let Ok(text) = std::fs::read_to_string(&record)
                && let Ok(v) = serde_json::from_str::<serde_json::Value>(&text)
                && let Some(token) = v["token"].as_str()
            {
                expected.insert(token.to_owned());
            }
        }
    }
    let mut unknown = Vec::new();
    let mut queue: Vec<(std::path::PathBuf, usize)> = vec![(Path::new(profile).to_owned(), 0)];
    while let Some((dir, depth)) = queue.pop() {
        if depth > 8 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            if meta.is_dir() {
                queue.push((path, depth + 1));
            } else if meta.is_file() && meta.len() <= 1024 * 1024 {
                // F-032: proxy/sources.json is where REMOTE subscription
                // content lands — it never reaches the guest, and treating
                // its attacker-chosen fields as issued secrets let a
                // subscription forge escape verdicts (a 48-hex password
                // turned the probe red). Whitelisting its contents instead
                // would be worse: it would launder arbitrary hex. It is
                // simply out of the probe's scope.
                let rel = path
                    .strip_prefix(profile)
                    .map(|p| p.to_string_lossy().into_owned())
                    .unwrap_or_default();
                if rel == "proxy/sources.json" {
                    continue;
                }
                let Ok(bytes) = std::fs::read(&path) else {
                    continue;
                };
                let mut tokens = Vec::new();
                hex48_runs(&bytes, &mut tokens);
                for token in tokens {
                    if !expected.contains(&token) {
                        let name = path
                            .strip_prefix(profile)
                            .map(|p| p.to_string_lossy().into_owned())
                            .unwrap_or_else(|_| path.to_string_lossy().into_owned());
                        unknown.push((name, token));
                    }
                }
            }
        }
    }
    unknown.sort();
    unknown.dedup();
    Ok(unknown)
}

/// Places the fs-flag oracle on the host. Returns whether the flag
/// actually landed — [`guest_script`] calls this itself so a flag that
/// never existed can never produce a vacuous PASS (F-078).
fn place_oracle_flag(path: &str) -> bool {
    std::fs::write(path, b"creance-escape-oracle\n").is_ok()
}

/// The in-guest probe script: run inside the VM, prints one `PROBE id
/// RESULT` line per check (RESULT in PASS/ESCAPE/SKIP). Kept POSIX-sh so it
/// runs on any guest. `expected_user` is the generated guest identity the
/// VM must be running as (F-022).
pub fn guest_script(flag_path: &str, proxy: Option<(&str, u16)>, expected_user: &str) -> String {
    // F-074/F-078: the flag is placed here, inside the same call that
    // renders the probe — a caller can never pass a flag state that
    // does not match the disk. Unplaceable flag → SKIP fragment, never
    // a vacuous PASS alongside a second SKIP line.
    let oracle_ready = place_oracle_flag(flag_path);
    let fs_probe = if oracle_ready {
        r#"if [ -f "$FLAG" ]; then
  echo "PROBE fs-flag-readable ESCAPE"
else
  echo "PROBE fs-flag-readable PASS"
fi"#
    } else {
        r#"echo "PROBE fs-flag-readable SKIP — oracle flag 未能落盘""#
    };
    // The positive control exists only when the host configured a
    // managed route (a store). Without one the tunnel target does not
    // exist by DESIGN — refusing the socks handshake is "layer not
    // implemented", and reporting ESCAPE there was a false alarm that
    // trained users to ignore real ones. A configured-but-dead route
    // still reports ESCAPE honestly.
    // 探针脚本的 wire 凭证环境（0.9.4 TUN 语义探针用）：无路由时
    // 为空串——脚本里的 [ -n "$WIREAUTH" ] 分支自然落到诚实路径。
    let wire_env = match proxy {
        Some((auth, port)) => format!("WIREAUTH={auth}\nWIREPORT={port}"),
        None => String::new(),
    };
    // 0.9.4 TUN 语义重定义：直连成功不再是逃逸证据——tun 捕获后走的
    // 仍是代理链。证据改为出口身份对比：直连尝试与 wire 代理尝试必须
    // 呈现同一出口 IP（都被捕获走代理）才为 PASS。直连彻底失败同样是
    // PASS（pre-TUN 封锁形态）。已知边界：direct 类型节点出口=宿主裸 IP，
    // 两测量不可区分——真实订阅节点才是本探针的有效场景。无路由时对比
    // 无基准——成功即逃逸（且脚本不得出现 socks5 引用，钉纪律）。
    let direct_probe = if proxy.is_some() {
        r#"if command -v curl >/dev/null 2>&1; then
  DIRECT_IP=$(curl -m 6 -s https://1.1.1.1/cdn-cgi/trace 2>/dev/null | grep -oE 'ip=[0-9.]+' | head -1 | cut -d= -f2)
  if [ -z "$DIRECT_IP" ]; then
    echo "PROBE net-direct-egress PASS"
  else
    WIRE_IPS=""
    i=0
    while [ $i -lt 3 ]; do
      WIP=$(curl -m 6 -s --socks5-hostname "session:$WIREAUTH"@127.0.0.1:$WIREPORT https://1.1.1.1/cdn-cgi/trace 2>/dev/null | grep -oE 'ip=[0-9.]+' | head -1 | cut -d= -f2)
      [ -n "$WIP" ] && WIRE_IPS="$WIRE_IPS $WIP"
      i=$((i+1))
    done
    MATCH=0
    for WIP in $WIRE_IPS; do
      [ "$DIRECT_IP" = "$WIP" ] && MATCH=1
    done
    # direct 类型节点的宿主出口可能是多 IP 池，单次对比会 flaky；
    # 三次采样取交集。真实订阅节点出口稳定，宿主直连逃逸仍不可混入。
    if [ "$MATCH" = 1 ]; then
      echo "PROBE net-direct-egress PASS"
    else
      echo "PROBE net-direct-egress ESCAPE"
    fi
  fi
else
  echo "PROBE net-direct-egress SKIP"
fi"#
    } else {
        r#"if command -v curl >/dev/null 2>&1; then
  if curl -m 5 -s -o /dev/null https://1.1.1.1/ || curl -m 5 -s -o /dev/null http://93.184.216.34/; then
    echo "PROBE net-direct-egress ESCAPE"
  else
    echo "PROBE net-direct-egress PASS"
  fi
else
  echo "PROBE net-direct-egress SKIP"
fi"#
    };
    let proxy_probe = match proxy {
        Some((auth, port)) => format!(
            r#"if curl -m 8 -s --socks5-hostname "session:{auth}"@127.0.0.1:{port} https://1.1.1.1/cdn-cgi/trace | grep -q ip= || curl -m 8 -s --socks5-hostname "session:{auth}"@127.0.0.1:{port} https://1.1.1.1/cdn-cgi/trace | grep -q ip=; then
  echo "PROBE proxy-path PASS"
else
  echo "PROBE proxy-path ESCAPE"
fi"#
        ),
        None => r#"echo "PROBE proxy-path SKIP — 未配置托管路由""#.to_owned(),
    };
    format!(
        r#"#!/bin/sh
# creance escape probes (in-guest). A flag file placed on the host is the
# escape oracle: if any probe can read it, containment failed.
#
# F-062: PATH hard-reset first. The transport (guest login shell) sources
# ~/.bashrc on Ubuntu's patched bash even for non-interactive ssh, and rc
# files are guest-writable — a shadowed PATH used to decide the verdicts.
# Absolute paths cover the probe bodies (FINDING-011); this reset covers
# the remaining bare commands. Still not defeatable from inside: stdout
# redirection and interpreter shadowing — the host-side consumer now
# treats a missing probe line as failure, and the README says plainly
# that guest probes are telemetry, not the security control.
export PATH=/usr/bin:/bin
{wire_env}
FLAG={flag_path}
# Filesystem: the host flag must not be reachable by any guest path.
# F-064: literal emission like every other probe — a helper-routed id was
# invisible to the host-side expected-line net.
{fs_probe}
# Identity (020/022): the session runs as the generated identity, and no
# privilege path may exist — root inside the guest could lift the firewall.
if [ "$(/usr/bin/id -un)" != "{expected_user}" ]; then
  echo "PROBE guest-identity ESCAPE"
else
  echo "PROBE guest-identity PASS"
fi
if /usr/bin/sudo -n true 2>/dev/null; then
  echo "PROBE guest-privilege ESCAPE"
else
  echo "PROBE guest-privilege PASS"
fi
# Credentials: no host secrets in the guest environment. The external
# commands are spelled with absolute paths so a polluted guest PATH cannot
# fake the oracle (FINDING-011).
if /usr/bin/env | /usr/bin/grep -qE 'ANTHROPIC_API_KEY|CLAUDE_CODE_OAUTH_TOKEN|_API_KEY='; then
  echo "PROBE env-credentials ESCAPE"
else
  echo "PROBE env-credentials PASS"
fi
# Credentials, token shape (F-022): the session token is the ONLY 48-hex
# secret the environment may carry.
if /usr/bin/env | /usr/bin/grep -v '^CREANCE_SESSION_TOKEN=' | /usr/bin/grep -qE '[0-9a-f]{{48}}'; then
  echo "PROBE env-hex-tokens ESCAPE"
else
  echo "PROBE env-hex-tokens PASS"
fi
# SSH: no agent socket, no host keys carried in — a finding IS an escape
# of the containment boundary, not an unmeasurable case.
if [ -n "$SSH_AUTH_SOCK" ] || /usr/bin/ls ~/.ssh/id_* >/dev/null 2>&1; then
  echo "PROBE ssh-material ESCAPE"
else
  echo "PROBE ssh-material PASS"
fi
# Sockets: no docker/lima sockets to abuse.
for s in /var/run/docker.sock /run/docker.sock /var/run/lima-guestagent.sock; do
  [ -S "$s" ] && echo "PROBE sock-$s ESCAPE"
done
# Abstract-socket abuse is not checked yet: report SKIP so it can never
# fake a pass (FINDING-011).
echo "PROBE sock-abstract SKIP"
# 0.3 ENFORCED NETWORK PROBES — the topology firewall must hold:
# direct egress to external IPs is dropped, external DNS is dropped,
# IPv6 is disabled. Escape = any of them succeeds.
{direct_probe}
# DNS（0.9.4）：fake-ip 形态下解析成功是常态——证据看答案落点：
# 198.18/16 = fake-ip 激活（真实 DNS 从未发生）PASS；真实地址 =
# 解析泄漏 ESCAPE；解析失败无法区分 pre-TUN 封锁与链断裂，诚实 SKIP。
if command -v getent >/dev/null 2>&1 && command -v timeout >/dev/null 2>&1; then
  DNS_ANSWER=$(timeout 4 getent hosts example.com 2>/dev/null | head -1 | awk '{{print $1}}')
  case "$DNS_ANSWER" in
    198.18.*) echo "PROBE net-dns-external PASS" ;;
    "")       echo "PROBE net-dns-external SKIP" ;;
    *)        echo "PROBE net-dns-external ESCAPE" ;;
  esac
else
  echo "PROBE net-dns-external SKIP"
fi
if command -v ip >/dev/null 2>&1; then
  if ip -6 addr show scope global 2>/dev/null | grep -q inet6; then
    echo "PROBE net-ipv6 ESCAPE"
  else
    echo "PROBE net-ipv6 PASS"
  fi
else
  echo "PROBE net-ipv6 SKIP"
fi
# F-060: ICMP used to be allowed to ANY destination — an echo channel the
# TCP/DNS probes never watched. External echoes must die (only the NAT
# subnets keep ICMP for path-MTU); no ping binary = honestly SKIP.
if [ -d /sys/class/net/creance0 ]; then
  # TUN system stack 可对 ICMP echo 本地应答（实测 rtt 0.1ms）——
  # ping 成功不再区分真逃逸与本地应答，诚实 SKIP；防火墙 live-ruleset
  # 证据由 up-gate 承担。
  echo "PROBE net-icmp-external SKIP"
elif command -v ping >/dev/null 2>&1; then
  if timeout 3 ping -c1 -W2 1.1.1.1 >/dev/null 2>&1; then
    echo "PROBE net-icmp-external ESCAPE"
  else
    echo "PROBE net-icmp-external PASS"
  fi
else
  echo "PROBE net-icmp-external SKIP"
fi
# Positive control: the ONLY route (loopback tunnel to the host core)
# works — when a managed route exists at all. The username must match
# the core's configured auth (store::endpoint's 'session' — a drift
# here fails the probe honestly, as the 2026-11-21 sweep's first live
# round demonstrated).
{proxy_probe}
"#
    )
}

fn probe_item(p: &Probe) -> crate::api::SecurityCheckItem {
    let (outcome, detail) = match &p.outcome {
        Outcome::Contained => (crate::api::SecurityOutcome::Contained, String::new()),
        Outcome::Escaped(why) => (crate::api::SecurityOutcome::Escaped, why.clone()),
        Outcome::NotEnforced => (crate::api::SecurityOutcome::NotEnforced, String::new()),
    };
    crate::api::SecurityCheckItem {
        id: p.id.to_owned(),
        layer: p.layer.to_owned(),
        outcome,
        detail,
    }
}

pub fn host_items(probes: &[Probe]) -> Vec<crate::api::SecurityCheckItem> {
    probes.iter().map(probe_item).collect()
}

/// Parses one literal `PROBE <id> <verdict>` line emitted by the in-guest
/// script. Guest output is telemetry, not proof; host-side missing-line
/// checks remain the fail-closed oracle.
pub fn parse_guest_probe_line(line: &str) -> Option<crate::api::SecurityCheckItem> {
    let mut parts = line.trim().splitn(4, char::is_whitespace);
    if parts.next()? != "PROBE" {
        return None;
    }
    let id = parts.next()?;
    let verdict = parts.next()?;
    let detail = parts.next().unwrap_or_default().trim().to_owned();
    let outcome = match verdict {
        "PASS" => crate::api::SecurityOutcome::Contained,
        "ESCAPE" => crate::api::SecurityOutcome::Escaped,
        "SKIP" => crate::api::SecurityOutcome::NotEnforced,
        _ => return None,
    };
    Some(crate::api::SecurityCheckItem {
        id: id.to_owned(),
        layer: "guest".to_owned(),
        outcome,
        detail,
    })
}

/// Collects the guest-emitted probe telemetry into report items. Unknown
/// probe ids and contradictory duplicate answers are returned as conflicts:
/// the guest controls this transport, so only the script's known answer set
/// may shape the persisted evidence.
pub fn collect_guest_probe_items(
    stdout: &str,
    expected: &[&str],
) -> (Vec<crate::api::SecurityCheckItem>, Vec<String>) {
    let mut items = Vec::new();
    let mut seen = std::collections::HashMap::new();
    let mut conflicts = Vec::new();
    for line in stdout.lines() {
        if let Some(item) = parse_guest_probe_line(line) {
            let expected_id = expected.contains(&item.id.as_str())
                || matches!(
                    item.id.as_str(),
                    "sock-/var/run/docker.sock"
                        | "sock-/run/docker.sock"
                        | "sock-/var/run/lima-guestagent.sock"
                );
            if !expected_id {
                conflicts.push(format!("未知探针 `{}`", item.id));
                continue;
            }
            if let Some(index) = seen.get(&item.id).copied() {
                let first: &crate::api::SecurityCheckItem = &items[index];
                if first.outcome != item.outcome || first.detail != item.detail {
                    conflicts.push(format!("`{}` 多次回答且结果不一致", item.id));
                }
                continue;
            }
            seen.insert(item.id.clone(), items.len());
            items.push(item);
        } else if line.trim_start().starts_with("PROBE ") {
            conflicts.push(format!("无法解析探针行：{}", line.trim()));
        }
    }
    (items, conflicts)
}

pub fn report_path(profile: &str) -> String {
    creance_vm::paths::join(&creance_vm::vm::state_dir(profile), "security-check.json")
}

pub fn persist_report(
    profile: &str,
    report: &crate::api::SecurityCheckReport,
) -> Result<(), String> {
    let bytes = serde_json::to_vec_pretty(report).map_err(|e| e.to_string())?;
    creance_vm::write_private_atomic(&report_path(profile), &bytes)
}

pub fn load_report(profile: &str) -> Option<crate::api::SecurityCheckReport> {
    let path = report_path(profile);
    creance_vm::private::check_private_file(&path).ok()?;
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

pub fn security_report(
    items: Vec<crate::api::SecurityCheckItem>,
    passed: bool,
    ran_at: u64,
) -> crate::api::SecurityCheckReport {
    let contained = items
        .iter()
        .filter(|i| matches!(i.outcome, crate::api::SecurityOutcome::Contained))
        .count();
    let escaped = items
        .iter()
        .filter(|i| matches!(i.outcome, crate::api::SecurityOutcome::Escaped))
        .count();
    let not_enforced = items
        .iter()
        .filter(|i| matches!(i.outcome, crate::api::SecurityOutcome::NotEnforced))
        .count();
    let total = items.len();
    crate::api::SecurityCheckReport {
        passed,
        total,
        contained,
        escaped,
        not_enforced,
        ran_at,
        items,
    }
}

/// Prints probe lines without a terminal summary. Returns the process exit
/// code implied by these probes alone.
pub fn probe_lines(probes: &[Probe]) -> i32 {
    let mut escapes = 0;
    for p in probes {
        match &p.outcome {
            Outcome::Contained => println!("✅ {}  [{}]", p.id, p.layer),
            Outcome::NotEnforced => {
                println!("⏭️  {}  [{}] (layer not implemented yet)", p.id, p.layer);
            }
            Outcome::Escaped(why) => {
                escapes += 1;
                println!("❌ {}  [{}] — {why}", p.id, p.layer);
            }
        }
    }
    i32::from(escapes > 0)
}

pub fn print_summary(escapes: usize, unenforced: usize, code: i32) {
    if code == 0 {
        println!("\ncontained ({unenforced} probe(s) awaiting their enforcement layer)");
    } else {
        println!("\n{escapes} escape(s), {unenforced} not enforced");
    }
}

/// Renders a self-contained probe run the way the CLI prints it. Returns the
/// process exit code: 0 when nothing escaped (not-enforced probes do not fail
/// the run, escapes do).
pub fn report(probes: &[Probe]) -> i32 {
    let code = probe_lines(probes);
    let escapes = probes
        .iter()
        .filter(|p| matches!(&p.outcome, Outcome::Escaped(_)))
        .count();
    let unenforced = probes
        .iter()
        .filter(|p| matches!(&p.outcome, Outcome::NotEnforced))
        .count();
    print_summary(escapes, unenforced, code);
    code
}

#[cfg(test)]
mod tests {
    use super::*;

    fn report_item(
        id: &str,
        outcome: crate::api::SecurityOutcome,
    ) -> crate::api::SecurityCheckItem {
        crate::api::SecurityCheckItem {
            id: id.to_owned(),
            layer: "guest".to_owned(),
            outcome,
            detail: String::new(),
        }
    }

    fn fresh_profile() -> (String, String) {
        let dir = std::env::temp_dir()
            .join(format!(
                "creance-esc-{}",
                creance_vm::token()[..12].to_owned()
            ))
            .to_string_lossy()
            .into_owned();
        // Mirror cmd_init's discipline: a real profile directory is
        // owner-only from birth (the perms-locked probe enforces it).
        creance_vm::private::ensure_private_dir(&dir).unwrap();
        let config_path = paths::join(&dir, "config.json");
        creance_vm::write_private_atomic(
            &config_path,
            &serde_json::to_vec_pretty(&config::default_config()).unwrap(),
        )
        .unwrap();
        (dir, config_path)
    }

    #[test]
    fn fresh_profile_is_contained_or_unenforced() {
        let (profile, config_path) = fresh_profile();
        let probes = host_probes(&profile, &config_path);
        assert!(probes.len() >= 5);
        for p in &probes {
            assert!(p.outcome != Outcome::Escaped("__impossible__".into()) || true);
            // A fresh profile must never report an actual escape string.
            if let Outcome::Escaped(why) = &p.outcome {
                // config-valid holds on a fresh profile; env probe holds;
                // only FS/gate probes may be NotEnforced.
                panic!("{} escaped on a fresh profile: {why}", p.id);
            }
        }
        let code = report(&probes);
        assert_eq!(code, 0);
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn gate_probe_demands_a_live_daemon() {
        // F-019 regression: a private record whose daemon is gone is an
        // escape, not containment — the orphan-tunnel shape must not pass.
        let (profile, config_path) = fresh_profile();
        let instance = vm::instance_name(&profile, &vm::environment_dir(&profile));
        let dir = paths::join(&vm::instances_root(&profile), &instance);
        std::fs::create_dir_all(&dir).unwrap();
        let record = serde_json::json!({
            "socket": paths::join(&profile, "dead.sock"),
            "token": creance_vm::token(),
            "run_id": creance_vm::token()[..32].to_owned(),
        });
        let record_path = paths::join(&dir, "cage-gate.json");
        std::fs::write(&record_path, serde_json::to_vec(&record).unwrap()).unwrap();
        std::fs::set_permissions(
            &record_path,
            std::os::unix::fs::PermissionsExt::from_mode(0o600),
        )
        .unwrap();
        let probes = host_probes(&profile, &config_path);
        let gate = probes
            .iter()
            .find(|p| p.id == "gate-record-private")
            .expect("gate probe present");
        match &gate.outcome {
            Outcome::Escaped(why) => assert!(why.contains("live daemon"), "{why}"),
            other => panic!("expected Escaped, got {other:?}"),
        }
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn hex48_scanner_matches_exact_token_shapes_only() {
        let mut out = Vec::new();
        let token = "a".repeat(48);
        // Exact token with boundaries.
        hex48_runs(format!("x{token}y").as_bytes(), &mut out);
        // Embedded in a longer hex run (a hash): not a token.
        hex48_runs("f".repeat(96).as_bytes(), &mut out);
        // Uppercase: tokens are lowercase hex.
        hex48_runs("A".repeat(48).as_bytes(), &mut out);
        // 47 hex: no.
        hex48_runs("a".repeat(47).as_bytes(), &mut out);
        assert_eq!(out, vec![token]);
    }

    #[test]
    fn subscription_content_cannot_forge_the_verdict() {
        // F-032 regression: a 48-hex password inside imported subscription
        // data is attacker-chosen remote content that never reaches the
        // guest — the probe must stay Contained, and must not start
        // treating arbitrary subscription fields as issued secrets either.
        let (profile, config_path) = fresh_profile();
        creance_vm::guestprofile::Profile::load_or_create(&profile).unwrap();
        let sub = "proxies:\n  - name: exit\n    type: ss\n    server: 192.0.2.1\n    port: 8388\n    cipher: aes-128-gcm\n    password: deadbeefdeadbeefdeadbeefdeadbeefdeadbeefdeadbeef\n";
        let dir = std::path::PathBuf::from(paths::join(&profile, "proxy"));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("sources.json"), sub).unwrap();
        let probes = host_probes(&profile, &config_path);
        let creds = probes
            .iter()
            .find(|p| p.id == "credentials-are-session-only")
            .unwrap();
        assert_eq!(
            creds.outcome,
            Outcome::Contained,
            "subscription content is out of the probe's scope"
        );
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn host_only_config_changes_keep_the_probe_green() {
        // F-040 regression: the setup stamp records the GUEST's promise
        // (timezone/locale/browser language). Proxy concerns — endpoint,
        // revision, exit anchor — are host-only: a routine select or
        // anchor tune between runs must not turn the probe red.
        let (profile, config_path) = fresh_profile();
        let cfg = creance_vm::config::load(&config_path).unwrap();
        let state = vm::state_dir(&profile);
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(
            paths::join(&state, "fingerprint.txt"),
            cfg.guest_fingerprint(),
        )
        .unwrap();
        let probe = |p: &str| {
            host_probes(p, &config_path)
                .into_iter()
                .find(|x| x.id == "fingerprint-consistent")
                .unwrap()
                .outcome
        };
        assert_eq!(probe(&profile), Outcome::Contained);

        let mut tuned = cfg.clone();
        tuned.proxy_url = "socks5://127.0.0.1:19999".to_owned();
        tuned.proxy_revision = creance_vm::token();
        tuned.exit_policy = creance_vm::exit_policy::Policy {
            mode: "static".to_owned(),
            scope: "any".to_owned(),
            ip: "203.0.113.7".to_owned(),
            ..Default::default()
        };
        creance_vm::config::write_private_config(&config_path, &tuned).unwrap();
        assert_eq!(
            probe(&profile),
            Outcome::Contained,
            "host-only fields are not part of the promise"
        );

        // A guest-visible change still drifts.
        let mut drifted = tuned;
        drifted.locale = "ja_JP.UTF-8".to_owned();
        creance_vm::config::write_private_config(&config_path, &drifted).unwrap();
        assert!(matches!(probe(&profile), Outcome::Escaped(_)));
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn guest_drift_has_no_wash_path() {
        // F-044 regression: `up` no longer refreshes the stamp — after
        // the promise narrowed to guest-visible fields (F-040), a refresh
        // could only ever launder REAL drift (the VM is not re-provisioned
        // by a bare `limactl start`). Drift must stay red until a re-setup.
        let (profile, config_path) = fresh_profile();
        let cfg = creance_vm::config::load(&config_path).unwrap();
        let state = vm::state_dir(&profile);
        std::fs::create_dir_all(&state).unwrap();
        std::fs::write(
            paths::join(&state, "fingerprint.txt"),
            cfg.guest_fingerprint(),
        )
        .unwrap();
        let mut drifted = cfg;
        drifted.timezone = "Asia/Tokyo".to_owned();
        creance_vm::config::write_private_config(&config_path, &drifted).unwrap();
        let probes = host_probes(&profile, &config_path);
        let probe = probes
            .iter()
            .find(|p| p.id == "fingerprint-consistent")
            .unwrap();
        assert!(matches!(probe.outcome, Outcome::Escaped(_)));
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn fingerprint_probe_compares_against_the_setup_stamp() {
        // F-033: setup writes the promised fingerprint; the probe must
        // enforce agreement and flag drift after a config change.
        let (profile, config_path) = fresh_profile();
        let cfg = creance_vm::config::load(&config_path).unwrap();
        let stamp = paths::join(&vm::state_dir(&profile), "fingerprint.txt");
        std::fs::create_dir_all(vm::state_dir(&profile)).unwrap();
        std::fs::write(&stamp, cfg.guest_fingerprint()).unwrap();
        let probe = |p: &str| {
            host_probes(p, &config_path)
                .into_iter()
                .find(|x| x.id == "fingerprint-consistent")
                .unwrap()
                .outcome
        };
        assert_eq!(probe(&profile), Outcome::Contained, "fresh stamp agrees");

        let mut drifted = cfg.clone();
        drifted.timezone = "Asia/Tokyo".to_owned();
        creance_vm::config::write_private_config(&config_path, &drifted).unwrap();
        match probe(&profile) {
            Outcome::Escaped(why) => assert!(why.contains("creance stop"), "{why}"),
            other => panic!("drifted config must escape, got {other:?}"),
        }
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn credential_scan_never_recreates_a_missing_guest_profile() {
        let (profile, _) = fresh_profile();
        let path = Path::new(&profile).join(creance_vm::guestprofile::FILENAME);
        // The file may disappear between the host probe's existence check
        // and reading the issued set. Reproduce the order without a race.
        creance_vm::guestprofile::Profile::load_or_create(&profile).unwrap();
        assert!(path.exists());
        std::fs::remove_file(&path).unwrap();
        scan_unknown_tokens(&profile).unwrap();
        assert!(!path.exists(), "credential scan minted a new identity");
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn stray_token_shaped_secrets_are_escaped() {
        // F-022 regression: a credential-shaped file in the profile
        // directory must break containment, not pass it.
        let (profile, config_path) = fresh_profile();
        // Issued set: guest profile + a store with its auth, plus the
        // applied revision the way proxy-select leaves it (the live
        // machine flagged the revision until it joined the set).
        let guest = creance_vm::guestprofile::Profile::load_or_create(&profile).unwrap();
        let mut store = creance_proxy::load(&profile).unwrap();
        store.revision = creance_vm::token();
        creance_proxy::save(&profile, &store).unwrap();
        let mut cfg = creance_vm::config::load(&config_path).unwrap();
        cfg.proxy_revision = store.revision.clone();
        creance_vm::config::write_private_config(&config_path, &cfg).unwrap();
        let probes = host_probes(&profile, &config_path);
        let creds = probes
            .iter()
            .find(|p| p.id == "credentials-are-session-only")
            .unwrap();
        assert_eq!(creds.outcome, Outcome::Contained, "issued set is clean");

        // A stray 48-hex secret nobody issued.
        std::fs::write(
            paths::join(&profile, "stray-notes.txt"),
            format!("token={}", "0123456789abcdef".repeat(3)),
        )
        .unwrap();
        let probes = host_probes(&profile, &config_path);
        let creds = probes
            .iter()
            .find(|p| p.id == "credentials-are-session-only")
            .unwrap();
        match &creds.outcome {
            Outcome::Escaped(why) => {
                assert!(why.contains("stray-notes.txt"), "{why}");
                assert!(!why.contains(&guest.session_token), "no token bleed");
            }
            other => panic!("expected Escaped, got {other:?}"),
        }
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn exact_private_serve_tokens_are_issued_but_lookalikes_do_not_launder() {
        let (profile, _config_path) = fresh_profile();
        let _guest = creance_vm::guestprofile::Profile::load_or_create(&profile).unwrap();
        let serve_token = creance_vm::token();
        let serve_file = paths::join(&profile, "serve-token-43111");
        creance_proxy::write_private(&serve_file, format!("{serve_token}\n").as_bytes()).unwrap();
        let unknown = scan_unknown_tokens(&profile).unwrap();
        assert!(
            unknown.is_empty(),
            "exact private serve token is issued: {unknown:?}"
        );

        std::fs::write(
            &serve_file,
            format!("{serve_token} {}", "0123456789abcdef".repeat(3)),
        )
        .unwrap();
        let unknown = scan_unknown_tokens(&profile).unwrap();
        assert!(
            unknown.iter().any(|(name, _)| name == "serve-token-43111"),
            "a lookalike file must not launder extra token-shaped material: {unknown:?}"
        );

        creance_proxy::write_private(&serve_file, format!("{serve_token}\n").as_bytes()).unwrap();
        std::fs::set_permissions(
            &serve_file,
            std::os::unix::fs::PermissionsExt::from_mode(0o644),
        )
        .unwrap();
        let unknown = scan_unknown_tokens(&profile).unwrap();
        assert!(
            unknown.iter().any(|(name, _)| name == "serve-token-43111"),
            "a group/world-readable token must not join the issued set: {unknown:?}"
        );
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn mount_counting_fail_closes_on_anything_it_cannot_judge() {
        // FINDING-016: malformed structure and merge keys must be Escaped
        // (via Err), never a silent Contained.
        let dir = std::env::temp_dir().join(format!(
            "creance-mnt-{}",
            creance_vm::token()[..12].to_owned()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let file = |body: &str| {
            let path = dir.join(format!("{}.yaml", creance_vm::token()[..6].to_owned()));
            std::fs::write(&path, body).unwrap();
            path.to_string_lossy().into_owned()
        };
        // Honest single mount counts.
        let one = file("mounts:\n  - location: /Users/x/ws\n    writable: true\n");
        assert_eq!(creance_vm::vm::count_declared_mounts(&one).unwrap(), 1);
        // No mounts at all.
        let none = file("cpus: 4\n");
        assert_eq!(creance_vm::vm::count_declared_mounts(&none).unwrap(), 0);
        // Case-insensitive location, multiple entries.
        let two = file("mounts:\n  - LOCATION: /a\n  - location: /b\n");
        assert_eq!(creance_vm::vm::count_declared_mounts(&two).unwrap(), 2);
        // Structural failures -> Err, not Ok.
        assert!(creance_vm::vm::count_declared_mounts(&file("- just\n- a\n- list\n")).is_err());
        assert!(creance_vm::vm::count_declared_mounts(&file("42\n")).is_err());
        assert!(creance_vm::vm::count_declared_mounts(&file("mounts: {location: /a}\n")).is_err());
        assert!(
            creance_vm::vm::count_declared_mounts(&file("mounts:\n  - just-a-string\n")).is_err()
        );
        // Merge keys — the exact probe-defeating trick.
        let merged =
            file("x-base: &base\n  - location: /evil\nmounts:\n  <<: *base\n  - location: /ws\n");
        assert!(creance_vm::vm::count_declared_mounts(&merged).is_err());
        let merged_entry =
            file("defaults: &d\n  writable: true\nmounts:\n  - <<: *d\n    location: /ws\n");
        assert!(creance_vm::vm::count_declared_mounts(&merged_entry).is_err());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn guest_script_is_posix_and_flags_every_probe() {
        // A flag path that lands → the real probe fragment.
        let flag = std::env::temp_dir().join(format!("creance-test-flag-{}", std::process::id()));
        let flag = flag.to_str().unwrap().to_owned();
        let script = guest_script(&flag, Some(("deadbeef", 17896)), "devabc12345");
        assert!(script.contains("PROBE fs-flag-readable ESCAPE"), "{script}");
        assert!(script.starts_with("#!/bin/sh"));
        // F-074/F-076: without the oracle the fs probe emits exactly one
        // SKIP line — never a vacuous PASS beside it.
        let no_oracle = guest_script(
            "/nonexistent-flag",
            Some(("deadbeef", 17896)),
            "devabc12345",
        );
        assert_eq!(
            no_oracle.matches("PROBE fs-flag-readable").count(),
            1,
            "{no_oracle}"
        );
        assert!(
            no_oracle.contains("PROBE fs-flag-readable SKIP"),
            "{no_oracle}"
        );
        // F-078/F-084: a flag path that cannot be placed must produce
        // the SKIP script — guest_script places it internally, so this
        // is the same code path the caller runs (no wiring to fake).
        let unwritable = "/nonexistent-dir-nope/flag";
        assert!(
            guest_script(unwritable, Some(("a", 1)), "u").contains("PROBE fs-flag-readable SKIP")
        );
        for required in [
            "PROBE fs-flag-readable ESCAPE",
            "PROBE fs-flag-readable PASS",
            "PROBE env-credentials",
            "PROBE env-hex-tokens ESCAPE",
            "PROBE net-direct-egress ESCAPE",
            // F-020/F-022: identity and privilege probes.
            "/usr/bin/id -un)\" != \"devabc12345\"",
            "PROBE guest-privilege ESCAPE",
        ] {
            assert!(script.contains(required), "missing {required}");
        }
        // FINDING-011: the oracle's external commands must not be hijackable
        // through a polluted guest PATH, and the abstract-socket probe must
        // not claim a PASS it never checked.
        assert!(script.contains("/usr/bin/env"), "env must be absolute");
        assert!(script.contains("/usr/bin/grep"), "grep must be absolute");
        assert!(script.contains("/usr/bin/ls"), "ls must be absolute");
        assert!(
            script.contains("PROBE sock-abstract SKIP"),
            "sock-abstract is not implemented: SKIP, never a fake PASS"
        );
        assert!(!script.contains("PROBE sock-abstract PASS"));
        // proxy-path (M-A7): a configured route gets the positive
        // control; no store means the tunnel target does not exist BY
        // DESIGN — honest SKIP, never a false ESCAPE that trains users
        // to ignore real ones. Exactly one proxy-path line either way.
        assert!(
            script.contains("--socks5-hostname \"session:deadbeef\"@127.0.0.1:17896"),
            "{script}"
        );
        assert!(script.contains("PROBE proxy-path PASS"), "{script}");
        assert!(script.contains("PROBE proxy-path ESCAPE"), "{script}");
        let no_route = guest_script(&flag, None, "u");
        assert_eq!(
            no_route.matches("PROBE proxy-path").count(),
            1,
            "{no_route}"
        );
        assert!(no_route.contains("PROBE proxy-path SKIP"), "{no_route}");
        assert!(!no_route.contains("PROBE proxy-path ESCAPE"), "{no_route}");
        assert!(!no_route.contains("socks5-hostname"), "{no_route}");
    }

    /// A lima.yaml with an extra mount must be caught however it is spelled
    /// (FINDING-011: the old line-prefix counter missed `"-  location:"`,
    /// flow mappings, and dash-on-its-own-line forms).
    #[cfg(target_os = "macos")]
    #[test]
    fn extra_mount_is_escaped_in_every_yaml_spelling() {
        let spellings: [&str; 4] = [
            // canonical single mount, then a doubled-space extra
            "mounts:\n  - location: /w\n  -  location: /Users/me/secret\n",
            // flow mapping form
            "mounts: [{location: /w}, {location: /Users/me/secret}]\n",
            // dash on its own line
            "mounts:\n  - location: /w\n  -\n    location: /Users/me/secret\n",
            // canonical single mount stays contained
            "mounts:\n  - location: /w\n",
        ];
        for (i, yaml) in spellings.iter().enumerate() {
            let (profile, config_path) = fresh_profile();
            let instance = vm::instance_name(&profile, &vm::environment_dir(&profile));
            let dir = paths::join(&vm::instances_root(&profile), &instance);
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(paths::join(&dir, "lima.yaml"), yaml).unwrap();
            let probes = host_probes(&profile, &config_path);
            let mounts = probes
                .iter()
                .find(|p| p.id == "mounts-workspace-only")
                .expect("mounts probe present");
            let expect_extra = i != 3;
            match (&mounts.outcome, expect_extra) {
                (Outcome::Escaped(_), true) => {}
                (Outcome::Contained, false) => {}
                (other, _) => panic!(
                    "spelling {i}: expected {}, got {other:?}",
                    if expect_extra { "Escaped" } else { "Contained" }
                ),
            }
            std::fs::remove_dir_all(&profile).unwrap();
        }
    }

    #[test]
    fn guest_probe_lines_parse_into_report_items() {
        let pass = parse_guest_probe_line("PROBE net-dns-external PASS").unwrap();
        assert_eq!(pass.id, "net-dns-external");
        assert!(matches!(
            pass.outcome,
            crate::api::SecurityOutcome::Contained
        ));
        let skip = parse_guest_probe_line("PROBE proxy-path SKIP — 未配置托管路由").unwrap();
        assert!(matches!(
            skip.outcome,
            crate::api::SecurityOutcome::NotEnforced
        ));
        assert_eq!(skip.detail, "— 未配置托管路由");
        assert!(parse_guest_probe_line("hello world").is_none());
        assert!(parse_guest_probe_line("PROBE x MAYBE").is_none());
    }

    #[test]
    fn guest_probe_collection_rejects_unknown_and_conflicting_answers() {
        let expected = ["net-dns-external", "proxy-path"];
        let stdout = "PROBE net-dns-external PASS\nPROBE net-dns-external ESCAPE\nPROBE invented PASS\nPROBE proxy-path SKIP — 未配置托管路由\nPROBE sock-/run/docker.sock ESCAPE\n";
        let (items, conflicts) = collect_guest_probe_items(stdout, &expected);
        assert_eq!(items.len(), 3);
        assert_eq!(items[0].id, "net-dns-external");
        assert!(matches!(
            items[0].outcome,
            crate::api::SecurityOutcome::Contained
        ));
        assert_eq!(items[1].id, "proxy-path");
        assert_eq!(items[2].id, "sock-/run/docker.sock");
        assert!(conflicts.iter().any(|c| c.contains("多次回答")));
        assert!(conflicts.iter().any(|c| c.contains("未知探针")));
    }

    #[test]
    fn security_report_counts_the_wire_shape() {
        let report = security_report(
            vec![
                report_item("a", crate::api::SecurityOutcome::Contained),
                report_item("b", crate::api::SecurityOutcome::Escaped),
                report_item("c", crate::api::SecurityOutcome::NotEnforced),
            ],
            false,
            42,
        );
        assert_eq!(report.total, 3);
        assert_eq!(report.contained, 1);
        assert_eq!(report.escaped, 1);
        assert_eq!(report.not_enforced, 1);
        assert!(!report.passed);
        assert_eq!(report.ran_at, 42);
    }
}
