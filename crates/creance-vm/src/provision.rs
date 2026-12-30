//! The guest bootstrap script, shared by every environment backend.
//!
//! Lima delivers it through its `provision:` array; the QEMU backend packs
//! the same text into the cloud-init seed's `runcmd`. One script, one
//! contract: fingerprint supply first, best-effort toolchain second, and
//! the containment lockdown's runtime apply LAST — the section that must
//! never be skipped — while its persistence artifacts (rules file,
//! sysctl drop-in, boot unit) land before the toolchain leg so an
//! interrupted provision still converges to a contained guest next boot.

/// The Ubuntu LTS release every fresh environment installs.
pub const UBUNTU_RELEASE: &str = "24.04";

pub(crate) const NODE_X64: &str =
    "9d942932535988091034dc94cc5f42b6dc8784d6366df3a36c4c9ccb3996f0c2";
pub(crate) const MIHOMO_X64: &str =
    "223fab877e5795ce780ba39902e5f0b1113c1256ae244a7160f1165e017e9ccc";
pub(crate) const CHROME_X64: &str =
    "59e3b43f8b3aaa292238fbdcfb36a93127debd53e212510dcdc2cc8812b4b57e";
pub(crate) const CORE_X64: &str =
    "0a68807c7c93963bb66d07717fe0f3ac3945b422b525f8a1e19438d278d7ae11";

/// The guest bootstrap: fingerprint (timezone/locale) first, then the tool
/// chain. Guest networking is not yet gated (see ROADMAP); the apt step
/// runs on the VM's NAT until the cage network layer is in place.
/// `nat_allows` is the backend's own virtual hosts — the ONLY fixed
/// destinations the egress lockdown permits (DHCP/ICMP to the gateway).
/// Each backend passes its own: allowing a foreign backend's subnet lets
/// the VM NAT route it straight out the host NIC (F-073).
/// The exact bytes written to `/etc/iptables/rules.v4` — the SINGLE
/// source of truth for that file (F-094): the bootstrap heredoc embeds
/// this text and the up-gate probe (`escape::egress_probe_script`)
/// byte-compares the on-disk file against it, so no second renderer
/// can drift and no `-I`/whitespace/NUL/reordered spelling can read as
/// the canonical ruleset.
pub fn rules_v4_text(nat_allows: &[&str]) -> String {
    let mut out = String::from(
        "*filter\n:INPUT ACCEPT [0:0]\n:FORWARD ACCEPT [0:0]\n:OUTPUT DROP [0:0]\n\
         -A OUTPUT -o lo -j ACCEPT\n\
         -A OUTPUT -o creance0 -j ACCEPT\n\
         -A OUTPUT -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT\n\
         -A OUTPUT -p udp --dport 67 -d 255.255.255.255 -j ACCEPT\n",
    );
    for host in nat_allows {
        out.push_str(&format!(
            "-A OUTPUT -p udp --dport 67 -d {host}/32 -j ACCEPT\n-A OUTPUT -p icmp -d {host}/32 -j ACCEPT\n"
        ));
    }
    out.push_str("COMMIT\n");
    out
}

/// The first-boot toolchain leg's deadlines. The backend that owns the
/// wait around this script picks the pair: QEMU's `up` can wait for a slow
/// host link, while `limactl start` gives up after ten minutes and so keeps
/// the smaller budget it has always had.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ToolchainBudget {
    /// Hard deadline for the whole leg, boot and lockdown excluded.
    pub total_secs: u64,
    /// Only `apt-get update` has its own deadline. Package installs
    /// still share the overall budget.
    pub apt_update_secs: u64,
}

impl ToolchainBudget {
    /// QEMU's wait is sized above this budget (see `CLOUD_INIT_WAIT`).
    pub const QEMU: Self = Self {
        total_secs: 3600,
        apt_update_secs: 900,
    };
    /// `limactl start` only waits ten minutes; this leaves room for boot
    /// and the lockdown that follow the leg.
    pub const LIMA: Self = Self {
        total_secs: 300,
        apt_update_secs: 90,
    };
}

/// The backend-specific inputs of the guest's network lock and first boot.
/// Grouped so `guest_bootstrap` does not grow one parameter per backend.
#[derive(Clone, Copy, Debug)]
pub struct FirstBoot<'a> {
    /// NAT endpoints excluded from TUN routing, allowed for DHCP and ICMP.
    pub nat_allows: &'a [&'a str],
    /// Deadlines for the first-boot toolchain leg.
    pub budget: ToolchainBudget,
}

/// Shell fragment shared by the guest desktop and interactive SSH launches.
pub const SESSION_UTF8: &str = include_str!("display/utf8.sh");

fn desktop_setup(username: &str) -> String {
    include_str!("desktop/setup.sh")
        .replace("@SESSION@", username)
        .replace("@INSTALLER@", include_str!("desktop/installer.py"))
        .replace("@REQUEST@", include_str!("desktop/request"))
        .replace("@TRUST@", include_str!("desktop/trust.json"))
}

/// A live check runs with the existing session UID. Only the read-only
/// verifier, template fragments and digests are sent through guest stdin.
pub fn desktop_service_probe() -> String {
    use sha2::{Digest, Sha256};
    let source = include_str!("desktop/service_read.py");
    let raw = include_str!("desktop/setup.sh");
    let mut units = String::new();
    for tag in ["SERVICE", "SOCKET", "DESKTOP_ARMOR"] {
        let start = format!("<<'{tag}'\n");
        let end = format!("\n{tag}\n");
        let Some((section, _)) = raw
            .split_once(&start)
            .and_then(|(_, rest)| rest.split_once(&end))
        else {
            return "exit 1\n".into();
        };
        units.push_str(&start);
        units.push_str(section);
        units.push_str(&end);
    }
    // Same trailing newline as the first-boot heredocs.
    let digest = |text: &str| hex::encode(Sha256::digest(format!("{text}\n")));
    let expected = serde_json::json!({
        "request": digest(include_str!("desktop/request")),
        "installer.py": digest(include_str!("desktop/installer.py")),
        "trust.json": digest(include_str!("desktop/trust.json")),
    });
    let setup = serde_json::Value::String(units);
    format!(
        "/usr/bin/python3 -IB - <<'CREANCE_VERIFY'\n{source}\nprint(verify_live(Path('/'), {setup}, {expected}))\nCREANCE_VERIFY\n"
    )
}

/// Emit a self-contained recovery tool. No profile, live SSH or root credentials.
#[cfg(target_os = "linux")]
pub fn desktop_service_kit() -> String {
    use base64::Engine as _;
    let frozen = base64::engine::general_purpose::STANDARD.encode(desktop_setup("@SESSION@"));
    include_str!("desktop/maintenance.py")
        .replace("# @SERVICE_READ@", include_str!("desktop/service_read.py"))
        .replace("@PAYLOAD@", &frozen)
}

pub fn guest_bootstrap(
    locale: &str,
    timezone: &str,
    browser_language: &str,
    session_token: &str,
    hostname: &str,
    username: &str,
    first_boot: FirstBoot<'_>,
) -> String {
    let nat_allows = first_boot.nat_allows;
    let budget = first_boot.budget;
    let rules_v4 = rules_v4_text(nat_allows);
    // TUN 出口核心的路由排除：NAT 宿主机端点不进代理捕获（控制面/
    // wire 走的是它们）——按后端参数化，QEMU 与 Lima 各自的宿主段。
    let route_excludes = nat_allows
        .iter()
        .map(|h| format!("    - {h}/32\n"))
        .collect::<String>();
    // B 类 L1 纠偏后的设备画像：只提供 provision 能变成事实的
    // 稳定屏幕尺寸（由 username 派生、跨重建稳定）；不再渲染 JS 注入。
    let device = crate::deviceprofile::DeviceProfile::derive(username);
    let screen_width = device.screen_width;
    let screen_height = device.screen_height;
    // S1: the stamp under the toolchain leg and the host's status read one
    // audit — two lists of what a complete toolchain is would drift.
    let toolchain_audit = crate::toolchain::AUDIT;
    let toolchain_budget = budget.total_secs;
    let apt_update_timeout = budget.apt_update_secs;
    let seed_mount = if budget == ToolchainBudget::QEMU {
        r#"  if mount -t vfat -o ro,nodev,nosuid,noexec LABEL=CIDATA "$work/seed"; then
    seed="$work/seed"
    trap "umount \"$seed\" && rm -rf -- \"$work\"" EXIT
  fi"#
    } else {
        ""
    };
    let fetch_pinned = include_str!("fetch-pinned.sh");
    let (node_secs, network_secs, chrome_secs) = if budget == ToolchainBudget::LIMA {
        (45, 45, 90)
    } else {
        (240, 180, 600)
    };
    // Only the base64 alphabet crosses both nested shell parsers. Keep the
    // C literals out of Rust format strings and the guest shell entirely.
    use base64::Engine as _;
    let display_build =
        base64::engine::general_purpose::STANDARD.encode(crate::display::first_boot());
    let desktop_setup = desktop_setup(username);
    format!(
        r#"#!/bin/sh
set -e
export CREANCE_SESSION_TOKEN={session_token}
hostnamectl set-hostname {hostname} 2>/dev/null || true
# F-045: the guest-visible fingerprint fields get a real supply path —
# the confined agent can perceive the promise (Go injected CAGE_* at
# guest start; without this, browser_language was a vacuous promise that
# still forced re-setups). The names carry no product brand: guest
# processes see these, and a constant brand prefix is a fleet marker.
cat > /etc/profile.d/session-env.sh <<'SESSENV'
export SESSION_TZ={timezone}
export SESSION_LOCALE={locale}
export SESSION_LANGUAGE={browser_language}
SESSENV
# Existing-guest convergence (M-A6): Lima used to inject the host
# system proxy into /etc/environment (rewritten to the dead usernet
# gateway — a route credential that must never be guest-side). The
# lima.yaml env blanks only protect NEWLY created instances; this leg
# runs on every provision replay and strips every injected spelling, so
# pre-fix guests converge on their next boot instead of needing a
# rebuild.
sed -i -E '/^(http|https|ftp|all|no)_proxy=/Id' /etc/environment 2>/dev/null || true
# Shared guest X session for native clients, OAuth and the workbench.
# Xvnc is loopback-only. Closing the CLI forward leaves the desktop running.
# The workbench stops the session after explicit confirmation.
cat > /usr/local/bin/creance-oauth <<'OAUTHCHAN'
#!/bin/sh
TL="${{HOME:-/tmp}}/creance-oauth.log"
. /etc/profile.d/session-env.sh 2>/dev/null || true
case "${{1:-start}}" in
  start)
    export LANG="$SESSION_LOCALE"
    {SESSION_UTF8}
    if ! pgrep -f 'Xvnc :99' >/dev/null 2>&1; then
      # setsid: the invoking ssh session ends right after start; background
      # children must outlive its hangup to keep the channel alive.
      setsid Xvnc :99 -geometry {screen_width}x{screen_height} -depth 24 -rfbport 5900 -localhost -SecurityTypes None >>"$TL" 2>&1 &
      sleep 1
      # Keyring prompts belong on the guest display. Do not export the SSH
      # session, its environment, or host credentials into activated services.
      dbus-update-activation-environment --systemd DISPLAY=:99 || true
      setsid env DISPLAY=:99 openbox-session >>"$TL" 2>&1 &
    fi
    # A browser can join a native-only session later. Do not launch two.
    if [ "${{2:-}}" != native ] && ! pgrep -f '^/usr/local/bin/creance-browser( |$)' >/dev/null 2>&1; then
      # Timezone-follow: a gate-open observation may have parked the exit
      # canonical zone in ~/.creance-tz — it wins over the provision-time
      # SESSION_TZ.
      CREANCE_TZ="$(cat "${{HOME:-/tmp}}/.creance-tz" 2>/dev/null || echo "$SESSION_TZ")"
      setsid env TZ="$CREANCE_TZ" DISPLAY=:99 \
        /usr/local/bin/creance-browser --lang="$SESSION_LANGUAGE" \
        --start-maximized about:blank >>"$TL" 2>&1 &
    fi
    # STRICT-REVIEW §5.3 第二层：guest 不再有 websockify/Python 串流面——
    # Desktop reads X11 :99 directly. Only native OAuth clients need port 5900.
    echo 'oauth channel up (Xvnc :99 rfb 5900, host-bridged)'
    ;;
  stop)
    pkill -f 'creance-chrome' 2>/dev/null
    pkill -f 'openbox' 2>/dev/null
    pkill -f 'Xvnc :99' 2>/dev/null
    echo 'oauth channel down'
    ;;
  keyring)
    if [ -x /usr/bin/gnome-keyring-daemon ]; then echo gnome-libsecret; fi
    ;;
  status)
    pgrep -f 'Xvnc :99' >/dev/null 2>&1 && echo up || echo down
    ;;
esac
OAUTHCHAN
# Guest 认证桥调用端（0.7 插件协议）：token/端口不落 provision——
# daemon 每次启动轮换，`up` 后经 ssh 写 ~/.creance-gate。这里只装
# 调用端：读凭据 → POST /control action=plugin。可执行位在内层
# toolchain 块里置（顶层禁 chmod/install）。
cat > /usr/local/bin/creance-call <<'PLGCALL'
#!/bin/sh
G="${{HOME:-/tmp}}/.creance-gate"
[ -f "$G" ] || {{ echo 'gate bridge material missing' >&2; exit 1; }}
PORT="$(sed -n '1p' "$G")"
TOK="$(sed -n '2p' "$G")"
NAME="${{1:-}}"
[ -n "$NAME" ] || {{ echo 'usage: creance-call <plugin> [args…]' >&2; exit 2; }}
shift
ARGS="["
for a in "$@"; do
  esc=$(printf '%s' "$a" | sed 's/\\/\\\\/g; s/"/\\"/g')
  ARGS="${{ARGS}}\"${{esc}}\","
done
ARGS="${{ARGS%,}}]"
BODY="{{\"action\":\"plugin\",\"plugin\":\"${{NAME}}\",\"args\":${{ARGS}}}}"
# --noproxy '*': any *_proxy env (e.g. a leftover /etc/environment
# injection on pre-fix guests) must never reroute this loopback POST.
exec curl --noproxy '*' -fsS -X POST -H "Authorization: Bearer ${{TOK}}" -H "Host: gate" \
  -H 'Content-Type: application/json' --data "$BODY" \
  "http://127.0.0.1:${{PORT}}/control"
PLGCALL
export DEBIAN_FRONTEND=noninteractive
locale-gen {locale} >/dev/null 2>&1 || true
update-locale LANG={locale} >/dev/null 2>&1 || true
# 0.3a LOCKDOWN PERSISTENCE — the durable layer lands BEFORE the
# network-dependent toolchain leg. iptables state lives in kernel RAM
# (F-059), and a script killed mid-provision leaves nothing behind to
# replay: runcmd is per-instance on cloud-init, so an interrupted first
# boot used to mean the lockdown section below never ran AND never
# re-ran — the guest stayed wide open behind a "done" status while
# every later `up` refused it. With the ruleset, the no-IPv6 drop-in and
# the boot-replay unit already on disk+enabled at this point, any later
# boot restores DROP before the network is up: an interrupted provision
# degrades to a contained guest, never an open one. The RUNTIME
# application still comes last, after the toolchain leg — provisioning
# needs the open NAT (F-054 bounds that window).
sysctl -w net.ipv6.conf.all.disable_ipv6=1 >/dev/null
printf 'net.ipv6.conf.all.disable_ipv6=1\n' > /etc/sysctl.d/99-creance-noipv6.conf
mkdir -p /etc/iptables
# F-060/F-073: the DHCP and ICMP allowances exist for the virtual NAT
# gateway (lease renewal, path-MTU signals), scoped to the /32 hosts
# this backend itself owns plus DHCP broadcast — a subnet-wide allow
# is a live exfil channel on any backend whose NAT does not own that
# range. This file is the single source of truth: the boot unit restores it verbatim and the
# runtime apply below replays the same file (no second copy to drift).
cat > /etc/iptables/rules.v4 <<'EGRESSRULES'
{rules_v4}EGRESSRULES
# The boot replay: restore the ruleset before the network is up, so no
# boot window exists with an open egress. Neutral name — the unit list
# is guest-visible.
cat > /etc/systemd/system/egress-lock.service <<'LOCKUNIT'
[Unit]
Description=Network egress policy
DefaultDependencies=no
After=systemd-modules-load.service
Before=network-pre.target
Wants=network-pre.target

[Service]
Type=oneshot
ExecStart=/usr/sbin/iptables-restore /etc/iptables/rules.v4
# F-082: the up-gate runs unprivileged and cannot read netfilter — the
# unit stamps the LIVE OUTPUT section into a root-owned file under /run
# (tmpfs; the guest user cannot write /run, so it cannot be forged).
ExecStartPost=/bin/sh -c '/usr/sbin/iptables-save -t filter | /usr/bin/grep -E "^:OUTPUT|^-A OUTPUT" > /run/egress-armed'
RemainAfterExit=yes

[Install]
WantedBy=multi-user.target
LOCKUNIT
systemctl daemon-reload
systemctl enable egress-lock.service >/dev/null
# Own-wire forwarder (A+B): a USER unit bridging loopback:PORT to the
# host's AF_VSOCK listener — the ssh -R wire's replacement. It waits on
# ~/.creance-wire (PORT=…) which the gate daemon pushes per open; linger
# keeps the user manager alive across boots so the unit re-arms on its
# own. socat arrives with the toolchain extras below.
mkdir -p /etc/systemd/user /var/lib/systemd/linger
touch "/var/lib/systemd/linger/{username}"
cat > /etc/systemd/user/creance-wire.service <<'WIREUNIT'
[Unit]
Description=creance own-wire forwarder
ConditionPathExists=%h/.creance-wire
# 与 gatewire 同一纪律（0.9.4）：fallback 路 ssh -R 已占用 guest 端
# 口，wire 材料文件两种传输都会推送——仅靠 .creance-wire 判定会在
# fallback 路上武装 socat 抢端口（F-A1）。vsock 标记只在桥真正在
# vsock 上时才落地。
ConditionPathExists=%h/.creance-vsock

[Service]
ExecStart=/bin/sh -c '. "$HOME/.creance-wire" && exec socat TCP-LISTEN:$PORT,bind=127.0.0.1,reuseaddr,fork VSOCK-CONNECT:2:$PORT'
Restart=always
RestartSec=3

[Install]
WantedBy=default.target
WIREUNIT
systemctl --global enable creance-wire.service
# Control-plane forwarder: the plugin bridge rides the same vsock instead
# of a permanent ssh -R (host-channel hygiene — no persistent forwarding
# process left in the host's ps). ~/.creance-gate's first line is the
# tcp_port lives there; the gate-sync push restarts this unit per rewrite.
# M-A4: the unit must arm ONLY on the vsock path. ~/.creance-gate is pushed
# on every backend (ssh -R fallback included — creance-call needs port +
# token there too), and ConditionPathExists re-arms at every boot where
# linger is enabled, so gating on it alone makes this unit fire on macOS
# and on vsock-less Linux hosts: socat then races the gatebridge ssh -R
# for the same loopback port — the F-A1 fight the sync-side `if cbridged`
# guard cannot reach, because systemd triggers the unit on its own.
# ~/.creance-vsock is the daemon-pushed marker landing only where the
# control plane is actually on vsock — the `cbridged` predicate,
# guest-side. The fallback push removes a stale marker on the same write.
cat > /etc/systemd/user/creance-gatewire.service <<'GATEWIREUNIT'
[Unit]
Description=creance control forwarder
ConditionPathExists=%h/.creance-gate
ConditionPathExists=%h/.creance-vsock

[Service]
ExecStart=/bin/sh -c 'read GP < "$HOME/.creance-gate" && exec socat TCP-LISTEN:$GP,bind=127.0.0.1,reuseaddr,fork VSOCK-CONNECT:2:$GP'
Restart=always
RestartSec=3

[Install]
WantedBy=default.target
GATEWIREUNIT
systemctl --global enable creance-gatewire.service
# Experimental ssh-over-vsock control forwarder (R4): host ssh may later use
# a ProxyCommand to reach guest sshd without any IP NIC. This must be a SYSTEM
# unit: in the no-NIC shape there is no first IP ssh login that could start a
# user manager, so a user unit would deadlock its own control plane. Inert
# until a host connects; sshd authentication is unchanged. ssh -R/IP remains
# the default until end-to-end vsock health evidence exists.
cat > /etc/systemd/system/creance-sshwire.service <<'SSHWIREUNIT'
[Unit]
Description=creance ssh control forwarder
ConditionPathExists=/dev/vsock
# The Lima guest agent listens on the same vsock port, and on a Lima guest
# this forwarder has no job: the control channel is `limactl shell`. Lima
# guests always carry the agent binary.
ConditionPathExists=!/usr/local/bin/lima-guestagent

[Service]
ExecStart=/usr/bin/socat VSOCK-LISTEN:2222,reuseaddr,fork TCP:127.0.0.1:22
Restart=always
RestartSec=3
# /dev/vsock is world-rw on Ubuntu guests and the forwarder only needs to
# connect sshd on loopback; root would be needless privilege inside the guest.
User={username}
Group={username}
NoNewPrivileges=true

[Install]
WantedBy=multi-user.target
SSHWIREUNIT
systemctl enable creance-sshwire.service >/dev/null
# Lima/vz has a /dev/vsock too, so the condition above used to pass there and
# the forwarder raced the guest agent for port 2222. The forwarder won: the
# agent failed for good, `limactl start` came back degraded and `creance up`
# returned 1 over a running VM. The agent won: the forwarder crash-looped
# every three seconds. A disk whose unit still carries the old condition may
# have started the forwarder over the agent earlier in THIS boot: give the
# port back, and only on a Lima guest, where the forwarder has no job.
if [ -x /usr/local/bin/lima-guestagent ]; then
  systemctl disable creance-sshwire.service >/dev/null 2>&1 || true
  systemctl stop creance-sshwire.service >/dev/null 2>&1 || true
  # socat leaves on SIGTERM with status 143; without this the stopped unit
  # sits in the failed-units list for the rest of the boot and reads as a fault.
  systemctl reset-failed creance-sshwire.service >/dev/null 2>&1 || true
  systemctl reset-failed lima-guestagent.service >/dev/null 2>&1 || true
  systemctl start lima-guestagent.service >/dev/null 2>&1 || true
fi
# Ubuntu needrestart otherwise restarts libc-linked services after unattended
# upgrades. Restarting this forwarder kills the whole cgroup — including the
# forked socat carrying the control session — so defer it until the next
# planned guest reboot. Same failure shape as the Canonical sshd-vsock E2E.
mkdir -p /etc/needrestart/conf.d
cat > /etc/needrestart/conf.d/creance-sshwire.conf <<'NEEDRESTART'
$nrconf{{override_rc}}{{qr(^creance-sshwire)}} = 0;
NEEDRESTART
# Toolchain installs are best-effort (F-031) AND time-bounded (F-054):
# `|| true` guards against failure, but a network BLACKHOLE neither
# fails nor succeeds — the provisioner's own timeout then killed the
# script mid-flight and the containment contract below never ran,
# shipping a VM with raw egress and passwordless sudo behind a green
# `up`. Every network step carries its own deadline, and the whole
# toolchain leg is wrapped in one hard budget so the contract section
# is always reached.
# The budget also has to leave room inside the wait of the backend that
# starts the VM. The QEMU `up` wait covers this budget, but `limactl start`
# gives up after ten minutes, and a leg allowed to run as long leaves
# nothing for the boot and the lockdown — tried on a real machine with
# 600s, `limactl start` gave up while the guest was still installing and
# `up` failed over a guest that went on provisioning. The caller therefore
# supplies the pair (`ToolchainBudget`): QEMU raises it for a slow link,
# Lima keeps 300s. A host that never answers is made cheap instead of the
# leg long: retries share a per-archive deadline and each connection has
# a 30s timeout.
TOOLCHAIN_BUDGET={toolchain_budget}
fresh_desktop=no
APT_OPTS="-o Acquire::http::Timeout=20 -o Acquire::Retries=1"
# The toolchain leg is best-effort, but never invisible: every step's
# outcome lands in /var/log/creance-toolchain.log so a missing binary is
# diagnosable after the lockdown makes the guest unreachable.
TLLOG=/var/log/creance-toolchain.log
# Replay guard (Mac M-A3 + 0.7.24 review): Lima re-runs this WHOLE
# script on every `limactl start`, and post-lockdown every network step
# below can only stall its own deadline against the dead wire — burning
# the full budget (minutes added to every boot) while the tail installs
# never land. The stamp is PERSISTENT (/var/lib, not tmpfs): borrowing
# the volatile firewall boot stamp depended on the lockdown unit
# starting before the provision replay at every boot — an ordering
# nothing declares. The
# semantics here are exact instead: downloads can only ever succeed on
# the pre-lockdown first boot, so once this leg has run to completion
# one single time, every later replay is hopeless BY DESIGN and skipped.
# An interrupted first boot (power loss mid-leg) writes no stamp and
# legitimately retries — the wire is still open until the lockdown leg
# below replays. cloud-init runs once either way.
# A leg CUT by its budget is a third case: the lockdown still follows, so a
# retry could never download either — it is skipped like a complete one,
# but under its own stamp, which lists what is missing.
if [ -f /var/lib/creance-toolchain-done ] || [ -f /var/lib/creance-toolchain-incomplete ]; then
  echo "toolchain skipped: the first-boot leg already ran (provision replay) $(date -u +%FT%TZ)" >> "$TLLOG" 2>/dev/null || true
else
fresh_desktop=yes
  # The log belongs to the only run that can install anything: a replay
  # appends its one line above and never erases that account.
  : >"$TLLOG" 2>/dev/null || true
  leg=ok
timeout "$TOOLCHAIN_BUDGET" sh -c '
  echo "toolchain start $(date -u +%FT%TZ)" >> /var/log/creance-toolchain.log
  ARCH=$(case "$(uname -m)" in aarch64) echo arm64;; *) echo x64;; esac)
  echo "arch=$ARCH" >> /var/log/creance-toolchain.log
  work=$(mktemp -d) || exit 1
  trap "rm -rf -- \"$work\"" EXIT
  seed=
  mkdir "$work/seed" || exit 1
{seed_mount}
{fetch_pinned}
  # node comes FIRST and with zero extra dependencies — curl and tar -z
  # ship in the base cloud image — so a fast nodejs.org wins even when the
  # apt mirror crawls (a crawling mirror used to eat the whole budget
  # before the pinned download ever ran). nodejs.org/dist ships whole
  # tarballs; bin/node is lifted out of the official one.
  # F-034: land on a temp name and mv into place — a partial corpse in
  # /usr/local/bin would shadow the apt fallback node.
  # curl ships in the base cloud image and its TLS stack survives
  # networks that fingerprint-filter python (live lesson: urllib died
  # with UNEXPECTED_EOF where curl sailed through).
  # Supply chain: the pinned tarball must match the recorded sha256
  # (nodejs.org/dist/v22.14.0/SHASUMS256.txt). A substituted tarball is
  # refused, not unpacked — the apt fallback below stays the way out.
  case "$ARCH" in
    x64)   CREANCE_NODE_SHA256={NODE_X64} ;;
    arm64) CREANCE_NODE_SHA256=8cf30ff7250f9463b53c18f89c6c606dfda70378215b2c905d0a9a8b08bd45e0 ;;
    *)     CREANCE_NODE_SHA256= ;;
  esac
  fetch_pinned {node_secs} "https://nodejs.org/dist/v22.14.0/node-v22.14.0-linux-$ARCH.tar.gz" "$CREANCE_NODE_SHA256" "$work/creance-node.tar.gz" >> /var/log/creance-toolchain.log 2>&1
  echo "node download rc=$?" >> /var/log/creance-toolchain.log
  # F-148: `$?` after `A && B || rm -f …` is the status of the rm — 0, every
  # time. The outcome is named before the cleanup arm gets its turn.
  node_install=ok
  [ -f "$work/creance-node.tar.gz" ] && tar -xzf "$work/creance-node.tar.gz" -C "$work" >> /var/log/creance-toolchain.log 2>&1 \
    && mv "$work/node-v22.14.0-linux-$ARCH/bin/node" /usr/local/bin/node.new 2>> /var/log/creance-toolchain.log \
    && mv /usr/local/bin/node.new /usr/local/bin/node 2>> /var/log/creance-toolchain.log \
    || {{ node_install=failed; rm -f /usr/local/bin/node.new "$work/creance-node.tar.gz"; }}
  echo "node install $node_install path=$(command -v /usr/local/bin/node 2>/dev/null || echo none)" >> /var/log/creance-toolchain.log
  # creance-egress（0.9.4）：guest 侧 mihomo——TUN 透明出口。与宿主核心
  # 同版本同钉板纪律；篡改的压缩包拒绝解压，install 失败不致命
  # （best-effort 腿）但会在日志里留 missing。
  case "$ARCH" in
    x64)   CREANCE_MH_SHA256={MIHOMO_X64}; CREANCE_MH_ARCH=amd64 ;;
    arm64) CREANCE_MH_SHA256=daaf78a6240a282cdfd75bcbf98fe321f6bd52765cc29e79f344191198f0b50f; CREANCE_MH_ARCH=arm64 ;;
    *)     CREANCE_MH_SHA256=; CREANCE_MH_ARCH= ;;
  esac
  if [ -n "$CREANCE_MH_SHA256" ]; then
    if [ "$ARCH" = x64 ] && [ -n "$seed" ] && [ -f "$seed/{CORE_X64}" ]; then
      fetch_pinned {network_secs} "" "{CORE_X64}" "$work/egress" >> /var/log/creance-toolchain.log 2>&1
      echo "mihomo seed rc=$?" >> /var/log/creance-toolchain.log
    else
      fetch_pinned {network_secs} "https://github.com/MetaCubeX/mihomo/releases/download/v1.19.34/mihomo-linux-$CREANCE_MH_ARCH-v1.19.34.gz" "$CREANCE_MH_SHA256" "$work/creance-mihomo.gz" >> /var/log/creance-toolchain.log 2>&1
      echo "mihomo download rc=$?" >> /var/log/creance-toolchain.log
      if [ -f "$work/creance-mihomo.gz" ]; then
        gunzip -c "$work/creance-mihomo.gz" > "$work/egress" 2>> /var/log/creance-toolchain.log || rm -f "$work/egress"
      fi
    fi
    mihomo_install=ok
    [ -s "$work/egress" ] && mv "$work/egress" /usr/local/bin/creance-egress.new 2>> /var/log/creance-toolchain.log \
      && chmod +x /usr/local/bin/creance-egress.new \
      && mv /usr/local/bin/creance-egress.new /usr/local/bin/creance-egress 2>> /var/log/creance-toolchain.log \
      || {{ mihomo_install=failed; rm -f /usr/local/bin/creance-egress.new "$work/creance-mihomo.gz"; }}
    echo "mihomo install $mihomo_install bin=$(command -v creance-egress || echo missing)" >> /var/log/creance-toolchain.log
  fi
  chmod +x /usr/local/bin/node /usr/local/bin/creance-call /usr/local/bin/creance-oauth /usr/local/bin/creance-browser 2>/dev/null || true
  # The pinned download dies fast on MITM-intercepting networks; the
  # apt fallback must therefore run EARLY — the base extras (git, xz —
  # curl and ca-certificates already ship in the image) sink to the end
  # so they can never eat the budget the node fallback needs.
  # The refresh is read-only, so it is the one apt step that is simply cut
  # when it stalls: seen on a real machine with the resolver not answering,
  # it sat on the whole budget and nothing after it ran.
  apt_update=ok
  timeout {apt_update_timeout} apt-get update -qq >> /var/log/creance-toolchain.log 2>&1 || apt_update=failed
  echo "apt update $apt_update" >> /var/log/creance-toolchain.log
  # socat is not optional tooling: the own-wire/gatewire forwarders exec
  # it. It goes EARLY — the extras line at the tail can die to a spent
  # budget, and a missing socat is a silent wire outage, not a cosmetic
  # gap (live lesson: the extras line never ran, gatewire crash-looped).
  apt-get install '"$APT_OPTS"' -y -qq socat xz-utils bzip2 fonts-liberation >> /var/log/creance-toolchain.log 2>&1 || true
  node_fallback=skipped
  [ -x /usr/local/bin/node ] || {{ node_fallback=ok; apt-get install '"$APT_OPTS"' -y -qq nodejs npm >> /var/log/creance-toolchain.log 2>&1 || node_fallback=failed; }}
  echo "node fallback $node_fallback node=$(command -v node || echo missing)" >> /var/log/creance-toolchain.log
  # Browser in guest (0.7.0): Chrome for Testing — the official Google
  # build with versioned URLs, so the supply chain is pinnable like the
  # node tarball above. A substituted zip is refused, not unpacked. The
  # runtime deps come from apt (best-effort, like the rest of this leg).
  case "$ARCH" in
    x64)   CREANCE_CFT_SHA256={CHROME_X64}; CREANCE_CFT_DIR=linux64 ;;
    arm64) CREANCE_CFT_SHA256=91669b5de79af808d498037dd974e4b09461776a1b5240b3bb656abd17e5d3ab; CREANCE_CFT_DIR=linux-arm64 ;;
    *)     CREANCE_CFT_SHA256=; CREANCE_CFT_DIR= ;;
  esac
  if [ -n "$CREANCE_CFT_SHA256" ]; then
    fetch_pinned {chrome_secs} "https://storage.googleapis.com/chrome-for-testing-public/158.0.8127.88/$CREANCE_CFT_DIR/chrome-$CREANCE_CFT_DIR.zip" "$CREANCE_CFT_SHA256" "$work/creance-chrome.zip" >> /var/log/creance-toolchain.log 2>&1
    echo "chrome download rc=$?" >> /var/log/creance-toolchain.log
    chrome_install=ok
    [ -f "$work/creance-chrome.zip" ] && apt-get install '"$APT_OPTS"' -y -qq unzip >> /var/log/creance-toolchain.log 2>&1 \
      && unzip -q -o "$work/creance-chrome.zip" -d "$work" >> /var/log/creance-toolchain.log 2>&1 \
      && mv "$work/chrome-$CREANCE_CFT_DIR" /usr/local/lib/creance-chrome 2>> /var/log/creance-toolchain.log \
      && ln -sf /usr/local/lib/creance-chrome/chrome /usr/local/bin/creance-browser 2>> /var/log/creance-toolchain.log \
      && chown root:root /usr/local/lib/creance-chrome/chrome_sandbox 2>> /var/log/creance-toolchain.log \
      && chmod 4755 /usr/local/lib/creance-chrome/chrome_sandbox 2>> /var/log/creance-toolchain.log \
      || {{ chrome_install=failed; rm -rf "$work/chrome-$CREANCE_CFT_DIR" "$work/creance-chrome.zip"; }}
    apt-get install '"$APT_OPTS"' -y -qq libnss3 libnspr4 libasound2t64 libatk-bridge2.0-0 libatk1.0-0 libcups2 libdrm2 libgbm1 libgtk-3-0 libxcomposite1 libxdamage1 libxkbcommon0 libxrandr2 libxfixes3 libpango-1.0-0 libcairo2 xdg-utils fonts-liberation >> /var/log/creance-toolchain.log 2>&1 || true
    apt-get install '"$APT_OPTS"' -y -qq tigervnc-standalone-server openbox >> /var/log/creance-toolchain.log 2>&1 || true
    echo "chrome install $chrome_install browser=$(command -v creance-browser || echo missing) vnc=$(command -v Xvnc || echo missing)" >> /var/log/creance-toolchain.log
  fi
  # Guest desktop runtimes only. The actual clients are downloaded on demand.
  apt-get install '"$APT_OPTS"' -y -qq python3 gpgv openssl curl dbus-x11 xdg-desktop-portal-gtk libsecret-1-0 gnome-keyring libxtst6 libnotify4 libpipewire-0.3-0t64 libx11-xcb1 libxcb-dri3-0 libxkbcommon-x11-0 libgl1 libusb-1.0-0 libtss2-esys-3.0.2-0t64 libtss2-mu-4.0.1-0t64 libtss2-tcti-device0t64 mesa-vulkan-drivers >> /var/log/creance-toolchain.log 2>&1 || true
  apt-get install '"$APT_OPTS"' -y -qq git socat xz-utils >> /var/log/creance-toolchain.log 2>&1 || true
  # Guest display build.
  # A dropped archive can strand the whole compiler after lockdown. Only
  # reacquire packages, never replay dpkg or run a build on a partial set.
  display_packages() {{
    /usr/bin/env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin HOME=/root DEBIAN_FRONTEND=noninteractive /usr/bin/apt-get install '"$APT_OPTS"' -y -qq --no-install-recommends "$1" gcc libc6-dev libxdamage-dev libxfixes-dev libxext-dev libx11-dev libxtst-dev libavcodec-dev libavutil-dev >> /var/log/creance-toolchain.log 2>&1
  }}
  if (display_packages --download-only || display_packages --download-only) &&
     display_packages --no-download &&
     /usr/bin/printf "%s" "{display_build}" | /usr/bin/base64 -d | /usr/bin/env -i PATH=/usr/bin:/bin LC_ALL=C /bin/sh -eu >> /var/log/creance-toolchain.log 2>&1; then
    echo "display installed" >> /var/log/creance-toolchain.log
  else
    echo "display install failed" >> /var/log/creance-toolchain.log
  fi
  echo "toolchain end $(date -u +%FT%TZ) node=$(/usr/local/bin/node -v 2>/dev/null || command -v node || echo missing)" >> /var/log/creance-toolchain.log
' || leg=cut
  # The outcome is read off the disk, the same way whether the leg ran to
  # its end or was cut: a leg that ended with a download failed is no more
  # complete than a cut one. Cut by its budget it used to be stamped done
  # all the same, and the half-finished guest was reported as a ready
  # environment. The leg ran exactly once either way — behind the lockdown
  # no later boot can download — so both stamps skip later replays; the
  # second one lists what is missing.
  if [ "$leg" = ok ]; then
    TL_OUTCOME="the first-boot leg ended with tools missing"
  else
    TL_OUTCOME="the first-boot budget of ${{TOOLCHAIN_BUDGET}}s ran out"
  fi
  TL_MISSING=$({toolchain_audit})
  if [ -z "$TL_MISSING" ]; then
    touch /var/lib/creance-toolchain-done 2>/dev/null || true
  else
    {{
      echo "incomplete $(date -u +%FT%TZ): $TL_OUTCOME"
      echo "$TL_MISSING"
      echo "dpkg audit lines: $(dpkg --audit 2>/dev/null | wc -l | tr -d " ")"
    }} > /var/lib/creance-toolchain-incomplete 2>/dev/null || true
  fi
fi
# Browser sandbox: Ubuntu 24.04 confines unprivileged user namespaces
# through AppArmor, and for Chrome for Testing the setuid helper of the leg
# above is not enough — it dies with "No usable sandbox!". This profile
# grants the user-namespace capability to that one executable and nothing
# else: every other program stays under the stock restriction. It is written
# on every replay, so an existing disk picks it up on its next boot, whether
# or not the browser leg got far enough.
mkdir -p /etc/apparmor.d
cat > /etc/apparmor.d/creance-browser <<'AAPROFILE'
abi <abi/4.0>,
include <tunables/global>

profile creance-browser /usr/local/lib/creance-chrome/chrome flags=(unconfined) {{
  userns,
}}
AAPROFILE
apparmor_parser -r /etc/apparmor.d/creance-browser >/dev/null 2>&1 || true
# N8 CHANNEL OWNERSHIP (F-149, the second half) — the host asks the guest
# questions over ssh and must hear the guest, not the session user. Three
# things on that path were the session user's to write, and each was shown
# on a real machine to answer for the guest or to swallow the question:
# ~/.ssh/rc, which sshd runs before every command; the options on the line
# of the instance key in ~/.ssh/authorized_keys — a forced command among
# them — which replace every command once a connection is authenticated
# afresh; and ~/.bashrc, which Ubuntu's bash reads on the way, because
# sshd starts commands through the account's login shell. Now sshd runs
# no user rc files and takes the key from a file root owns, written here
# on every boot from the plain key lines of the user's own file — a line
# that carries options is not carried over; and the login shell is
# /bin/sh, which reads nothing it is not asked to. An environment created
# before this converges on its next boot. The key file is pointed at only
# once it holds a key: a guest nobody can reach is worse than one that
# answers honestly.
umask 022
mkdir -p /etc/ssh/creance_authorized_keys 2>/dev/null || true
GUEST_HOME=$(getent passwd {username} | cut -d: -f6)
OWNED_KEYS=/etc/ssh/creance_authorized_keys/{username}
if [ -n "$GUEST_HOME" ] && [ -r "$GUEST_HOME/.ssh/authorized_keys" ]; then
  awk 'NF >= 2 && $1 ~ /^(ssh-ed25519|ecdsa-sha2-nistp256|ecdsa-sha2-nistp384|ecdsa-sha2-nistp521|ssh-rsa|sk-ssh-ed25519@openssh[.]com|sk-ecdsa-sha2-nistp256@openssh[.]com)$/ {{ print $1, $2 }}' "$GUEST_HOME/.ssh/authorized_keys" > "$OWNED_KEYS.new" 2>/dev/null || true
  [ -s "$OWNED_KEYS.new" ] && cat "$OWNED_KEYS.new" > "$OWNED_KEYS" 2>/dev/null || true
  rm -f "$OWNED_KEYS.new"
fi
mkdir -p /etc/ssh/sshd_config.d 2>/dev/null || true
cat > /etc/ssh/sshd_config.d/00-creance.conf.creance <<'SSHDCONF'
PermitUserRC no
PermitUserEnvironment no
SSHDCONF
[ -s "$OWNED_KEYS" ] && echo "AuthorizedKeysFile /etc/ssh/creance_authorized_keys/%u" >> /etc/ssh/sshd_config.d/00-creance.conf.creance
cat /etc/ssh/sshd_config.d/00-creance.conf.creance > /etc/ssh/sshd_config.d/00-creance.conf 2>/dev/null || true
rm -f /etc/ssh/sshd_config.d/00-creance.conf.creance
if sshd -t >/dev/null 2>&1; then
  systemctl reload ssh.service >/dev/null 2>&1 || true
else
  rm -f /etc/ssh/sshd_config.d/00-creance.conf
fi
usermod -s /bin/sh {username} 2>/dev/null || true
# 0.3b TOPOLOGY LOCKDOWN — runtime apply, LAST and unskippable: the
# guest's only wire out is the ssh -R tunnel to the host-side core on
# this machine's own loopback (managed from the host after boot).
# Everything else, including DNS and IPv6, is dropped. The ruleset comes
# from the file written above — the same bytes the boot unit replays —
# so the applied set and the persisted set cannot drift. Lima replays
# this script on every start and cloud-init runs it once; restore is
# idempotent either way. (`up` additionally verifies behaviorally; see
# main.rs.) The unit is started rather than replaying the ruleset by
# hand so the armed stamp (F-082) is written by the same
# code path that will run at every later boot — one apply, one stamp.
# `restart`, not `start`: a RemainAfterExit oneshot already active is a
# no-op under start, but Lima replays this script and must re-apply
# + re-stamp.
# systemd-resolved 的 127.0.0.53 stub 在 loopback，TUN 的 dns-hijack
# 捕不到它；若上游仍是 slirp 提供的 NAT DNS，查询只会撞防火墙。
# 受控 VM 里把每条 networkd 链路的 DNS 固定为 1.1.1.1 并忽略 DHCP
# DNS——systemd-resolved 的上游查询出 loopback 后被 TUN/fake-ip 捕获。
# 社区同案：mihomo 自己 resolvectl 写入在非 root core 下静默失败。
for net in /run/systemd/network/*.network; do
  [ -e "$net" ] || continue
  base=$(basename "$net")
  mkdir -p "/etc/systemd/network/$base.d"
  cat > "/etc/systemd/network/$base.d/creance-dns.conf" <<'DNSDROPIN'
[Network]
DNS=1.1.1.1
DNSSEC=no

[DHCPv4]
UseDNS=no

[DHCPv6]
UseDNS=no

[IPv6AcceptRA]
UseDNS=no
DNSDROPIN
done
# The per-link drop-ins above cannot exist in a no-NIC runtime boot: there
# is no networkd link to attach them to. A global route-only domain keeps
# systemd-resolved pointed at a real upstream address shape even with zero
# physical interfaces; the query itself is still captured by the TUN core
# fake-ip/dns-hijack path, or dropped fail-closed while the gate is closed.
mkdir -p /etc/systemd/resolved.conf.d
cat > /etc/systemd/resolved.conf.d/creance-dns.conf <<'RESOLVEDDROPIN'
[Resolve]
DNS=1.1.1.1
Domains=~.
RESOLVEDDROPIN
systemctl restart systemd-networkd
systemctl restart systemd-resolved

# creance-egress TUN 透明代理（0.9.4）：guest 内 mihomo 让所有工具
# 零感知正确出网——fake-ip 意味着 DNS 在 guest 从不真实解析，DNS 丢
# 弃锁不再误杀兼容性，反泄漏牙齿反而更强。上游 = wire 的 socks5
# （127.0.0.1 字面量，无 DNS 自举问题）；wire 端口/凭证由 daemon 推送
# 的 ~/.creance-wire 提供——与 creance-wire forwarder 同一份材料。
mkdir -p /etc/creance-egress
cat > /etc/creance-egress/config.template.yaml <<'EGRESSTPL'
log-level: warning
mode: rule
# QEMU/cloud 镜像常将 ipv6.conf.all.disable_ipv6=1；mihomo 默认
# ipv6:true 会尝试配置 v6 地址并以 EPERM 失败（社区同案）。本链
# 只需要 v4 透明出口，显式关闭。
ipv6: false
dns:
  enable: true
  listen: 0.0.0.0:1053
  enhanced-mode: fake-ip
  fake-ip-range: 198.18.0.1/16
  nameserver:
    - 1.1.1.1
    - 8.8.8.8
tun:
  enable: true
  stack: system
  device: creance0
  auto-route: true
  auto-detect-interface: false
  dns-hijack:
    - any:53
    - tcp://any:53
  route-exclude-address:
{route_excludes}    - 127.0.0.0/8
proxies:
  - name: egress
    type: socks5
    server: 127.0.0.1
    port: __WIREPORT__
    username: session
    password: __WIREAUTH__
    udp: false
rules:
  - MATCH,egress
EGRESSTPL
cat > /usr/local/bin/creance-egress-run <<'EGRESSRUN'
#!/bin/sh
# 从 daemon 推送的 wire 材料渲染运行配置并 exec 出口核心。材料缺失
# = 闸从未开 = 按设计无出口；非零退出交给 Restart=always  retry。
# $HOME 而非 /home/<user> 字面量：Lima 的真实家目录带 .guest 后缀
# （passwd 权威），字面拼法在 Lima 上指向不存在的路径（M-094 实机
# 抓到：path 单元盯死径、egress 永远 inactive）。systemd 按 passwd
# 为 User= 服务正确设置 HOME。
WIREFILE="$HOME/.creance-wire"
[ -f "$WIREFILE" ] || exit 1
. "$WIREFILE"
[ -n "$PORT" ] && [ -n "$AUTH" ] || exit 1
RUNDIR="$HOME/.creance-egress"
mkdir -p "$RUNDIR" || exit 1
umask 077
sed -e "s/__WIREPORT__/$PORT/" -e "s/__WIREAUTH__/$AUTH/" /etc/creance-egress/config.template.yaml > "$RUNDIR/config.yaml"
exec /usr/local/bin/creance-egress -d "$RUNDIR" -f "$RUNDIR/config.yaml"
EGRESSRUN
cat > /etc/systemd/system/creance-egress.service <<'EGRESSUNIT'
[Unit]
Description=creance transparent egress core
After=network-online.target

[Service]
# 顶层禁 chmod（钉纪律）——sh 调起不吃执行位，与既有 discipline 同路。
ExecStart=/bin/sh /usr/local/bin/creance-egress-run
Restart=always
RestartSec=5
# 以宿主会话用户运行：wire 材料是该用户的 0600 私有文件，root
# 若无 CAP_DAC_OVERRIDE 反而读不到。只授予 TUN 所需的 NET_ADMIN；
# 该权能限定在 guest netns 内，不扩大到宿主机。
User={username}
Group={username}
AmbientCapabilities=CAP_NET_ADMIN
CapabilityBoundingSet=CAP_NET_ADMIN
NoNewPrivileges=true

[Install]
WantedBy=multi-user.target
EGRESSUNIT
cat > /etc/systemd/system/creance-egress.path <<'EGRESSPATH'
[Unit]
Description=wire material watcher for the egress core

[Path]
# wire 材料每次开闸被 daemon 重写——内容变化即重启核心，端口/凭证
# 跟随最新材料，无需宿主反向执行特权命令。
PathExists=/home/{username}/.creance-wire
PathChanged=/home/{username}/.creance-wire
Unit=creance-egress.service

[Install]
WantedBy=multi-user.target
EGRESSPATH
# M-094: the watcher unit needs the LITERAL home path, and Lima's real
# home carries a .guest suffix (/home/<user>.guest — passwd is the
# authority; a .linux symlink also exists but the bare spelling does
# not). Resolve once here and rewrite the unit BEFORE daemon-reload so
# the first activation already watches the right path. QEMU's standard
# /home/<user> is a no-op replacement. -i.bak is the one in-place form
# BOTH GNU and BSD sed parse identically (bare -i means backup-suffix
# to BSD); production guests are GNU, the host-executed stub is not.
GUEST_HOME=$(getent passwd {username} | cut -d: -f6)
EGRESSPATH_UNIT=/etc/systemd/system/creance-egress.path
[ -n "$GUEST_HOME" ] && sed -i.bak "s|/home/{username}|$GUEST_HOME|g" "$EGRESSPATH_UNIT" && rm -f "$EGRESSPATH_UNIT.bak" || true
systemctl daemon-reload
systemctl enable --now creance-egress.path >/dev/null

# Begin native desktop setup
if [ "$fresh_desktop" = yes ]; then
    if ! timeout 15 sh -e <<'CREANCE_DESKTOP_SETUP' >> "$TLLOG" 2>&1
{desktop_setup}
CREANCE_DESKTOP_SETUP
    then
        # Never adopt a pre-existing account or partial setup on replay.
        echo 'desktop installer unavailable' >> "$TLLOG" 2>/dev/null || true
        echo 'desktop installer unavailable' >&2 || true
    fi
fi
# End native desktop setup

systemctl restart egress-lock.service
# F-144: on a restart the egress core is already running when this replay
# begins — creance-egress.path fires at boot because ~/.creance-wire
# survives the session — and the networkd restart above has just wiped the
# TUN rules it built, with nothing left to rebuild them. Restart it once
# more here so its rules land after the replay. On a first boot there is no
# material and no running core: try-restart does nothing.
systemctl try-restart creance-egress.service >/dev/null 2>&1 || true

# 020 PRIVILEGE RETIREMENT — cloud-init unconditionally grants the guest
# user sudo (NOPASSWD, or a random password parked in ~/password when
# passwordlessSudo is false). The enforcement plane is only as strong as
# the weakest privilege path, so the grant dies here: without it the
# firewall above cannot be lifted from inside the guest.
SUDOERS=/etc/sudoers.d/90-cloud-init-users
[ -f "$SUDOERS" ] && sed -i '\#^{username} #d' "$SUDOERS" || true
passwd -l {username} 2>/dev/null || true
GUEST_HOME=$(getent passwd {username} | cut -d: -f6)
[ -n "$GUEST_HOME" ] && rm -f "$GUEST_HOME/password" || true
"#
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn script_with(budget: ToolchainBudget) -> String {
        guest_bootstrap(
            "en_US.UTF-8",
            "Asia/Shanghai",
            "en-US",
            "a".repeat(48).as_str(),
            "nitro-012a",
            "dev0123abcd",
            FirstBoot {
                nat_allows: &["10.0.2.2", "10.0.2.3"],
                budget,
            },
        )
    }

    /// The script as QEMU ships it: the slow-link budget.
    fn script() -> String {
        script_with(ToolchainBudget::QEMU)
    }

    #[test]
    fn browser_is_started_only_when_requested_and_can_join_a_native_desktop() {
        let bootstrap = script();
        let channel = bootstrap
            .split_once("<<'OAUTHCHAN'\n")
            .unwrap()
            .1
            .split_once("\nOAUTHCHAN")
            .unwrap()
            .0;
        // Run the shipped start branch with inert stand-ins, never a real X server.
        let channel = channel
            .replace("dbus-update-activation-environment", "dbus_update")
            .replace(". /etc/profile.d/session-env.sh", ":")
            .replace(">>\"$TL\" 2>&1 &", "")
            .replace("sleep 1", ":");
        let run = |mode: &str, running: &str| {
            let commands = format!(
                r#"
                pgrep() {{ case "$2" in
                    *Xvnc*) test "$RUNNING" != none ;;
                    *creance-browser*) test "$RUNNING" = both ;;
                    *) exit 3 ;;
                esac; }}
                dbus_update() {{ echo "session-bus $*"; }}
                setsid() {{ echo "$*"; }}
                {channel}"#
            );
            let out = std::process::Command::new("sh")
                .args(["-c", &commands, "test", "start", mode])
                .env_clear()
                .env("RUNNING", running)
                .env("HOME", "/dev/null")
                .output()
                .unwrap();
            assert!(out.status.success());
            String::from_utf8(out.stdout).unwrap()
        };
        let native = run("native", "none");
        assert!(native.contains("Xvnc :99"));
        assert!(native.contains("openbox-session"));
        assert!(
            native.contains("session-bus --systemd DISPLAY=:99"),
            "{native}"
        );
        assert!(!native.contains("--all"));
        assert!(channel.contains("keyring)"));
        assert!(channel.contains("-x /usr/bin/gnome-keyring-daemon"));
        assert!(
            bootstrap
                .lines()
                .any(|l| l.contains("apt-get install") && l.contains(" gnome-keyring "))
        );
        assert!(!native.contains("creance-browser"));
        assert!(run("", "none").contains("creance-browser"));
        let join = run("", "desktop");
        assert!(join.contains("creance-browser"));
        assert!(!join.contains("openbox-session"));
        assert!(!run("", "both").contains("creance-browser"));
        assert!(!run("native", "desktop").contains("creance-browser"));
    }

    #[test]
    fn lockdown_survives_reboots_and_scopes_its_allows() {
        // F-059: the lockdown must be an instance property — a boot-time
        // unit replays the saved rules, or a stop->up cycle hands back a
        // wide-open guest behind a green exit.
        let s = script();
        assert!(
            s.contains("iptables-restore /etc/iptables/rules.v4"),
            "a boot replay unit restores the rules"
        );
        assert!(
            s.contains("systemctl enable egress-lock.service"),
            "the replay unit is enabled"
        );
        // Unit semantics carry the ordering: Before=network-pre.target
        // makes the restore precede the network (textual order inside the
        // unit file is irrelevant — [Unit] precedes [Service] by format).
        assert!(
            s.contains("Before=network-pre.target"),
            "the restore unit orders itself before the network"
        );
        // F-060: DHCP and ICMP allows are destination-scoped to the NAT
        // subnets — no bare allowance may remain.
        for bare in ["-p udp --dport 67 -j ACCEPT", "-p icmp -j ACCEPT"] {
            assert!(!s.contains(bare), "bare allowance leaked: {bare}");
        }
        // F-073: only this backend's hosts, as /32 — never a foreign
        // backend's subnet.
        assert!(s.contains("-p icmp -d 10.0.2.2/32 -j ACCEPT"));
        assert!(s.contains("-p udp --dport 67 -d 10.0.2.3/32 -j ACCEPT"));
        for foreign in ["10.0.2.0/24", "192.168.5.0/24"] {
            assert!(
                !s.contains(foreign),
                "foreign/subnet allow leaked: {foreign}"
            );
        }
        // F-079: the pinned node toolchain is verified — the recorded
        // sha256s and the `sha256sum -c` gate must stay in the script.
        let s2 = script();
        assert!(s2.contains("sha256sum -c -"), "{s2}");
        assert!(s2.contains("9d942932535988091034dc94cc5f42b6dc8784d6366df3a36c4c9ccb3996f0c2"));
        assert!(s2.contains("8cf30ff7250f9463b53c18f89c6c606dfda70378215b2c905d0a9a8b08bd45e0"));
        // The persisted ruleset is the single source of truth: the same
        // file the boot unit restores is what the runtime apply replays —
        // no iptables-save capture (Lima's guestagent NAT used to leak
        // LIMADNS into rules.v4 that way), no second copy to drift.
        assert!(
            s.contains("cat > /etc/iptables/rules.v4"),
            "the ruleset is persisted to disk before the toolchain leg"
        );
        assert!(
            s.contains("ExecStart=/usr/sbin/iptables-restore /etc/iptables/rules.v4"),
            "the unit replays the persisted file verbatim"
        );
        assert!(
            s.contains("systemctl restart egress-lock.service"),
            "the runtime apply goes through the unit (restore + stamp)"
        );
        // Restore replaces the whole table — idempotent under Lima's
        // every-boot replay and cloud-init's once-run alike. iptables-save
        // is allowed only in the read-only /run/egress-armed stamp — never
        // into rules.v4 (LIMADNS contamination).
        assert!(
            !s.contains("iptables-save > /etc"),
            "no capture-based persistence into rules.v4 (LIMADNS contamination)"
        );
        assert!(
            !s.contains("iptables-save -f"),
            "no capture-based persistence into rules.v4 (LIMADNS contamination)"
        );
    }

    #[test]
    fn replay_restarts_the_egress_core_after_the_networkd_restart() {
        // F-144: a restart boots with the egress core already running (the
        // path unit fires on the wire material that survived the session)
        // and the replay's networkd restart wipes the TUN rules it built.
        // The replay must restart the core after that — and must not START
        // it: a first boot has no material, and `restart` would put the
        // unit into its five-second start loop before anything asked for it.
        let s = script();
        let networkd = s.find("systemctl restart systemd-networkd").unwrap();
        let lockdown = s.find("systemctl restart egress-lock.service").unwrap();
        let line = "systemctl try-restart creance-egress.service >/dev/null 2>&1 || true\n";
        let core = s
            .find(line)
            .expect("the replay must restart the egress core");
        assert!(
            networkd < lockdown && lockdown < core,
            "the core restart must come after the networkd restart: {s}"
        );
        assert_eq!(
            s.matches("systemctl try-restart creance-egress.service")
                .count(),
            1,
            "{s}"
        );
        for never in [
            "systemctl restart creance-egress.service",
            "systemctl start creance-egress.service",
            "systemctl enable creance-egress.service",
        ] {
            assert!(!s.contains(never), "{never}: {s}");
        }
        // Nothing touches systemd after it: the rules it builds stay.
        assert!(!s[core + line.len()..].contains("systemctl "), "{s}");
    }

    #[test]
    fn sshwire_stays_off_the_lima_guest_agents_port() {
        // The forwarder listens on guest vsock port 2222, which is also the
        // port of the Lima guest agent. On a Lima guest it must not run at
        // all, and a disk that still carries the old unit must give the
        // port back during the first replay with the new one.
        let s = script();
        let sshwire = s.split("SSHWIREUNIT").nth(1).expect("sshwire unit heredoc");
        assert!(
            sshwire.contains("ConditionPathExists=!/usr/local/bin/lima-guestagent"),
            "the unit must not start on a Lima guest: {sshwire}"
        );
        // The migration is gated on the Lima marker, and does four things
        // in order: disable, stop, reset the agent, start the agent.
        let guard = s
            .find("if [ -x /usr/local/bin/lima-guestagent ]; then\n")
            .expect("Lima-gated migration block");
        let block = s[guard..].split("\nfi\n").next().unwrap();
        let calls: Vec<&str> = block
            .lines()
            .filter_map(|l| l.trim().strip_prefix("systemctl "))
            .map(|c| c.split(" >/dev/null").next().unwrap())
            .collect();
        assert_eq!(
            calls,
            [
                "disable creance-sshwire.service",
                "stop creance-sshwire.service",
                "reset-failed creance-sshwire.service",
                "reset-failed lima-guestagent.service",
                "start lima-guestagent.service",
            ],
            "{block}"
        );
        // Nothing outside the guard touches the Lima agent, and the
        // forwarder is never started by hand anywhere.
        assert_eq!(s.matches("lima-guestagent.service").count(), 2, "{s}");
        assert_eq!(
            s.matches("systemctl reset-failed creance-sshwire.service")
                .count(),
            1,
            "{s}"
        );
        assert_eq!(
            s.matches("systemctl start creance-sshwire.service").count(),
            0,
            "{s}"
        );
        assert_eq!(
            s.matches("systemctl stop creance-sshwire.service").count(),
            1,
            "{s}"
        );
        // Every replay writes the unit, enables it, then undoes that on
        // Lima — in that order.
        let enabled = s
            .find("systemctl enable creance-sshwire.service >/dev/null\n")
            .unwrap();
        assert!(enabled < guard, "{s}");
    }

    #[test]
    fn the_channel_into_the_guest_belongs_to_root() {
        // N8 (F-149, the second half): nothing the session user can write
        // may run before a command the host sends, or stand in for it.
        let s = script();
        let replayed = s
            .find("apparmor_parser -r /etc/apparmor.d/creance-browser")
            .unwrap();
        let channel = s
            .find("# N8 CHANNEL OWNERSHIP")
            .expect("the channel into the guest is root's to configure");
        let lockdown = s.find("systemctl restart egress-lock.service").unwrap();
        assert!(
            replayed < channel && channel < lockdown,
            "closed on every replay, ahead of the lockdown that stays last"
        );
        let block = &s[channel..lockdown];
        assert!(block.contains("PermitUserRC no\n"), "{block}");
        assert!(block.contains("PermitUserEnvironment no\n"), "{block}");
        assert!(block.contains("usermod -s /bin/sh "), "{block}");
        // sshd reads the key from the file root owns — and only once that
        // file holds a key.
        let redirect = "AuthorizedKeysFile /etc/ssh/creance_authorized_keys/%u";
        assert_eq!(block.matches(redirect).count(), 1, "{block}");
        let line = block.lines().find(|l| l.contains(redirect)).unwrap();
        assert!(
            line.starts_with("[ -s \"$OWNED_KEYS\" ] && echo "),
            "the redirect waits for a key: {line}"
        );
        // That file is rebuilt on every boot out of the user's file...
        assert!(block.contains("' \"$GUEST_HOME/.ssh/authorized_keys\" > \"$OWNED_KEYS.new\""));
        // ...and replaced only when what was read this time holds a key.
        let kept = "[ -s \"$OWNED_KEYS.new\" ] && cat \"$OWNED_KEYS.new\" > \"$OWNED_KEYS\"";
        assert!(block.contains(kept), "{block}");
        // The file has to stay readable by the account sshd checks it for.
        let umask = block.find("umask 022\n").unwrap();
        assert!(umask < block.find(kept).unwrap(), "{block}");
        // A drop-in sshd cannot parse is taken back out, and nothing is
        // reloaded on its account: a guest nobody can reach helps no one.
        let check = block.find("if sshd -t >/dev/null 2>&1; then").unwrap();
        let reload = block.find("systemctl reload ssh.service").unwrap();
        let back_out = block
            .find("rm -f /etc/ssh/sshd_config.d/00-creance.conf\n")
            .unwrap();
        assert!(check < reload && reload < back_out, "{block}");
        assert!(!s.contains("PermitUserRC yes"));
    }

    #[test]
    fn only_a_plain_key_line_is_carried_into_the_file_root_owns() {
        // Executed, with the filter out of the script and the host's awk.
        let s = script();
        let start = s.find("awk 'NF >= 2").unwrap() + "awk '".len();
        let end = start + s[start..].find("}' \"$GUEST_HOME").unwrap() + 1;
        let program = &s[start..end];
        let dir = std::env::temp_dir().join(format!("creance-keys-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("authorized_keys");
        std::fs::write(
            &file,
            "ssh-ed25519 AAAAPLAIN lima\n\
             command=\"$HOME/.creance-forced\" ssh-ed25519 AAAAFORCED\n\
             from=\"10.0.0.*\",command=\"echo x\" ssh-rsa AAAARESTRICTED\n\
             no-pty ssh-ed25519 AAAANOPTY\n\
             # a comment\n\
             \n\
             ssh-rsa AAAARSA someone@host\n\
             ssh-ed25519\n",
        )
        .unwrap();
        let out = std::process::Command::new("awk")
            .arg(program)
            .arg(&file)
            .output()
            .unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert!(out.status.success(), "{:?}", out.stderr);
        assert_eq!(
            String::from_utf8_lossy(&out.stdout),
            "ssh-ed25519 AAAAPLAIN\nssh-rsa AAAARSA\n",
        );
    }

    #[test]
    fn goose_dependency_is_in_the_early_shared_toolchain_install() {
        let s = script();
        let apt = s
            .find("socat xz-utils bzip2 fonts-liberation")
            .expect("Goose bzip2");
        let browser = s
            .find("case \"$ARCH\" in\n    x64)   CREANCE_CFT_SHA256")
            .unwrap();
        assert!(apt < browser);
    }

    #[test]
    fn toolchain_leg_cut_by_its_budget_is_not_stamped_done() {
        // S1: the leg sits under one hard budget so the contract section is
        // always reached. Cut by that budget it used to be stamped done all
        // the same, and the half-finished guest was reported ready.
        let s = script();
        let marked = s.rfind("leg=ok\n").expect("the leg's outcome starts as ok");
        let leg = s.find("timeout \"$TOOLCHAIN_BUDGET\" sh -c '").unwrap();
        assert!(marked < leg, "{s}");
        assert!(
            s.contains("\n' || leg=cut\n"),
            "a cut leg must be told apart from one that ran to its end: {s}"
        );
        // The done stamp is gated on the audit coming back empty — not on
        // how the leg ended — and the other branch writes the other stamp.
        let audit = s
            .find(&format!("TL_MISSING=$({})", crate::toolchain::AUDIT))
            .expect("the stamp is read off the disk through the shared audit");
        let done = s.find("touch /var/lib/creance-toolchain-done").unwrap();
        let gate = s[..done]
            .rfind("if [ -z \"$TL_MISSING\" ]; then\n")
            .expect("the done stamp is gated on the audit");
        let otherwise = s[gate..].find("\n  else\n").unwrap() + gate;
        let incomplete = s.find("> /var/lib/creance-toolchain-incomplete").unwrap();
        assert!(
            leg < audit
                && audit < gate
                && gate < done
                && done < otherwise
                && otherwise < incomplete,
            "{s}"
        );
        // Nothing else stamps an outcome: the leg's own exit only words the
        // header of the incomplete stamp.
        let outcome = s.find("if [ \"$leg\" = ok ]; then\n").unwrap();
        assert!(
            outcome < audit && !s[outcome..audit].contains("creance-toolchain-"),
            "{s}"
        );
        // Both stamps skip later replays: behind the lockdown a retry can
        // only burn the budget.
        let guard = s
            .find("if [ -f /var/lib/creance-toolchain-done ] || [ -f /var/lib/creance-toolchain-incomplete ]; then\n")
            .unwrap();
        assert!(guard < marked, "{s}");
        assert_eq!(
            s.matches("creance-toolchain-incomplete").count(),
            2,
            "guard read + stamp write, no third spelling: {s}"
        );
        assert_eq!(
            s.matches("creance-toolchain-done").count(),
            2,
            "guard read + stamp write, no third spelling: {s}"
        );
    }

    #[test]
    fn the_stamp_follows_the_disk_whatever_became_of_the_leg() {
        // S1, executed: the block that stamps the leg's outcome, run for
        // real under `sh -e` on its own — for a cut leg, for a leg that ran
        // to its end with tools missing, and for a cut leg that had already
        // put everything in place. Only the last one is done.
        let s = script();
        let opener = "' || leg=cut\n";
        let start = s.find(opener).unwrap() + opener.len();
        let end = s[start..].find("\nfi\n# Browser sandbox:").unwrap() + start;
        let budget = s
            .lines()
            .find(|l| l.starts_with("TOOLCHAIN_BUDGET="))
            .unwrap();
        let dir = std::env::temp_dir().join(format!("creance-stamp-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("var/lib")).unwrap();
        // A PATH of the test's own making, so that what the host has
        // installed decides nothing: `date` answers a fixed moment, the
        // real `grep` counts for `ldd` and `touch` writes the stamp, and
        // the audit's second lookup is pointed at an empty directory.
        std::fs::create_dir_all(dir.join("toolbox")).unwrap();
        std::fs::create_dir_all(dir.join("empty")).unwrap();
        std::fs::create_dir_all(dir.join("full")).unwrap();
        std::fs::create_dir_all(dir.join("nowhere")).unwrap();
        #[cfg(unix)]
        for real in ["grep", "touch"] {
            std::os::unix::fs::symlink(format!("/usr/bin/{real}"), dir.join("toolbox").join(real))
                .unwrap();
        }
        let executable = |path: &std::path::Path, body: &str| {
            std::fs::write(path, body).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        };
        executable(
            &dir.join("toolbox/date"),
            "#!/bin/sh\necho 2026-12-13T08:16:14Z\n",
        );
        for tool in [
            "node",
            "creance-egress",
            "creance-browser",
            "Xvnc",
            "openbox",
        ] {
            executable(&dir.join("full").join(tool), "#!/bin/sh\nexit 0\n");
        }
        executable(
            &dir.join("full/creance-display"),
            "#!/bin/sh\n[ \"$1\" = --check ]\n",
        );
        // The walkthrough's guest: the browser in place, none of its
        // libraries.
        std::fs::create_dir_all(dir.join("no-libs")).unwrap();
        executable(
            &dir.join("no-libs/ldd"),
            "#!/bin/sh\necho 'libnss3.so => not found'\n",
        );
        let block = s[start..end]
            .replace("/var/lib/", &format!("{}/var/lib/", dir.display()))
            .replace("/usr/local/bin/", &format!("{}/nowhere/", dir.display()));
        // The lookup path is the toolbox plus whichever of the test's own
        // directories the case names, colon-separated.
        let run = |leg: &str, dirs: &str| {
            let block = if dirs.split(':').any(|d| d == "full") {
                block.replace("/nowhere/creance-display", "/full/creance-display")
            } else {
                block.clone()
            };
            let path = std::iter::once(format!("{}/toolbox", dir.display()))
                .chain(
                    dirs.split(':')
                        .map(|d| format!("{dir}/{d}", dir = dir.display())),
                )
                .collect::<Vec<_>>()
                .join(":");
            let out = std::process::Command::new("/bin/sh")
                .arg("-e")
                .arg("-c")
                .arg(format!("{budget}\nleg={leg}\n{block}"))
                .env("PATH", path)
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "stamp block aborted (rc={:?}): {}",
                out.status.code(),
                String::from_utf8_lossy(&out.stderr)
            );
            let done = dir.join("var/lib/creance-toolchain-done");
            let incomplete = dir.join("var/lib/creance-toolchain-incomplete");
            let stamped = done.exists();
            let text = std::fs::read_to_string(&incomplete).ok();
            let _ = std::fs::remove_file(&done);
            let _ = std::fs::remove_file(&incomplete);
            (stamped, text)
        };
        let cut = format!(
            "the first-boot budget of {}s ran out",
            budget.trim_start_matches("TOOLCHAIN_BUDGET=")
        );
        let ended = "the first-boot leg ended with tools missing";
        let nothing = "missing node\nmissing creance-egress\nmissing creance-browser\nmissing Xvnc\nmissing openbox\nmissing creance-display\n";
        for (leg, path, listed, header) in [
            ("cut", "empty", nothing, cut.as_str()),
            ("ok", "empty", nothing, ended),
            (
                "cut",
                "no-libs:full",
                "missing creance-browser runtime libraries\n",
                cut.as_str(),
            ),
        ] {
            let (done, incomplete) = run(leg, path);
            assert!(
                !done,
                "a leg with tools missing is not done (leg={leg}, {path})"
            );
            assert_eq!(
                incomplete.expect("the incomplete stamp is written"),
                format!("incomplete 2026-12-13T08:16:14Z: {header}\n{listed}dpkg audit lines: \n"),
                "leg={leg}, path={path}"
            );
        }
        let (done, incomplete) = run("cut", "full");
        assert!(done, "a cut leg that had put everything in place is done");
        assert!(incomplete.is_none(), "{incomplete:?}");
        assert!(incomplete.is_none(), "{incomplete:?}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn pinned_bootstrap_recovers_partial_tls_failures_and_refuses_bad_bytes() {
        // Exercise the actual sh fragment embedded in both cloud-init and Lima.
        let s = script();
        let start = s
            .find("fetch_pinned() (")
            .expect("bounded first-boot downloader");
        let end = start + s[start..].find("\n)").unwrap() + 2;
        let body = &s[start..end];
        assert!(!body.contains('\''));
        let cases = r#"
set -eu
if ! command -v sha256sum >/dev/null; then sha256sum() { shasum -a 256 "$@"; }; fi
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
cd "$work"
sleep() { :; }
curl() {
  test "$1" = -q || return 91
  case " $* " in *" -C - "*) ;; *) return 92;; esac
  while [ "$1" != -o ]; do shift; done
  part=$2
  n=$((n + 1))
  echo "$n" > count
  case "$mode:$n" in
    recover:1) return 35;;
    recover:2|range:1) printf a > "$part"; return 18;;
    recover:3) test "$(cat "$part")" = a || return 93; printf bc >> "$part";;
    range:2) return 33;;
    range:3) test ! -s "$part" || return 94; printf abc > "$part";;
    corrupt:*) printf broken > "$part";;
    dead:*) return 28;;
    cert:*) return 60;;
    *) return 95;;
  esac
}
pin=ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad
seed="$work/seed"
mkdir "$seed"
printf abc > "$seed/$pin"
mode=no_network
fetch_pinned 60 https://example.invalid "$pin" cached
test "$(cat cached)" = abc
test ! -e count
printf bogus > "$seed/$pin"
if fetch_pinned 60 https://example.invalid "$pin" tampered; then exit 7; fi
test ! -e tampered
test ! -e count
seed=
for mode in recover range corrupt dead cert; do
  n=0
  rc=0
  fetch_pinned 60 https://example.invalid "$pin" "$mode" || rc=$?
  case "$mode" in
    recover|range) test "$rc" = 0 && test "$(cat "$mode")" = abc && test "$(cat count)" = 3 || exit 1;;
    dead) test "$rc" = 28 && test "$(cat count)" = 5 || exit 2;;
    cert) test "$rc" = 60 && test "$(cat count)" = 1 || exit 3;;
    corrupt) test "$rc" != 0 && test "$(cat count)" = 1 || exit 4;;
  esac
  if [ "$rc" != 0 ]; then test ! -e "$mode"; fi
  test ! -e "$mode.part"
done
"#;
        let run = std::process::Command::new("/bin/sh")
            .args(["-c", &format!("{body}\n{cases}")])
            .output()
            .unwrap();
        assert!(run.status.success(), "{run:?}");
    }

    #[test]
    fn every_download_fails_fast_on_a_dead_host() {
        // F-054 keeps its hard budget; S1 gives a slow network room to
        // finish by making a host that never answers cost a connect
        // timeout instead of the kernel's two minutes.
        let s = script();
        let leg = s.find("timeout \"$TOOLCHAIN_BUDGET\" sh -c '").unwrap();
        let end = s[leg..].find("\n' || leg=cut\n").unwrap() + leg;
        let leg = &s[leg..end];
        assert_eq!(leg.matches("curl -q -fsSL ").count(), 1);
        assert!(leg.contains(r#"--connect-timeout 30 -m "$remaining" "#));
        assert!(leg.contains("--proto =https --proto-redir =https"));
        let calls: Vec<_> = leg
            .lines()
            .filter(|l| l.trim_start().starts_with("fetch_pinned "))
            .collect();
        assert_eq!(calls.len(), 4);
        assert!(calls[1].contains(CORE_X64));
        for (line, pin) in [calls[0], calls[2], calls[3]]
            .iter()
            .zip(["NODE", "MH", "CFT"])
        {
            assert!(line.contains(&format!("$CREANCE_{pin}_SHA256")), "{line}");
        }
    }

    #[test]
    fn the_install_log_line_says_whether_the_install_happened() {
        // F-148, executed: the node install as the script spells it, its
        // paths moved into a scratch directory, for a tarball that is there
        // and for one that is not.
        let s = script();
        let start = s.find("\n  node_install=ok\n").unwrap() + 1;
        let end = s[start..].find("\n  # creance-egress").unwrap() + start;
        let dir = std::env::temp_dir().join(format!("creance-f148-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let block = s[start..end]
            .replace("$work", &format!("{}/tmp", dir.display()))
            .replace("/usr/local/bin/", &format!("{}/bin/", dir.display()))
            .replace(
                "/var/log/creance-toolchain.log",
                &format!("{}/log", dir.display()),
            );
        let run = |tarball: bool| {
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(dir.join("bin")).unwrap();
            std::fs::create_dir_all(dir.join("tmp")).unwrap();
            if tarball {
                let unpacked = dir.join("tmp/node-v22.14.0-linux-x64/bin");
                std::fs::create_dir_all(&unpacked).unwrap();
                std::fs::write(unpacked.join("node"), "#!/bin/sh\n").unwrap();
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    std::fs::set_permissions(
                        unpacked.join("node"),
                        std::fs::Permissions::from_mode(0o755),
                    )
                    .unwrap();
                }
                let packed = std::process::Command::new("tar")
                    .arg("-czf")
                    .arg(dir.join("tmp/creance-node.tar.gz"))
                    .arg("-C")
                    .arg(dir.join("tmp"))
                    .arg("node-v22.14.0-linux-x64")
                    .status()
                    .unwrap();
                assert!(packed.success());
            }
            let out = std::process::Command::new("/bin/sh")
                .arg("-c")
                .arg(format!("ARCH=x64\n{block}"))
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "{}",
                String::from_utf8_lossy(&out.stderr)
            );
            std::fs::read_to_string(dir.join("log")).unwrap_or_default()
        };
        // No tarball — the download failed: the log says so.
        let log = run(false);
        assert!(log.contains("node install failed path=none"), "{log}");
        // A tarball: installed, and the binary is where the log says.
        let log = run(true);
        assert!(
            log.contains(&format!("node install ok path={}/bin/node", dir.display())),
            "{log}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_rc_line_never_reads_the_status_of_a_cleanup_arm() {
        // F-148: `$?` after `A && B || rm -f …`, or after `… || true`, is 0
        // by construction — the line says nothing about the command it
        // names. An rc line must follow a command that stands on its own.
        let s = script();
        let lines: Vec<&str> = s.lines().collect();
        let mut checked = 0;
        for (i, line) in lines.iter().enumerate() {
            // `cmd || echo "… rc=$?"` reads the failed command: that is the
            // idiom. A bare `echo` on a line of its own is what goes wrong.
            if !line.contains("rc=$?") || !line.trim_start().starts_with("echo ") {
                continue;
            }
            let mut first = i - 1;
            while first > 0 && lines[first - 1].ends_with('\\') {
                first -= 1;
            }
            let command = lines[first..i].join(" ");
            assert!(
                !command.contains("|| ") && !command.contains(" && "),
                "an rc line after a list reads its last arm: {command}"
            );
            checked += 1;
        }
        let downloaded = lines
            .iter()
            .filter(|l| l.trim_start().starts_with("fetch_pinned "))
            .count();
        assert_eq!(checked, downloaded, "each first-boot download logs its rc");
    }

    /// The leg's budget, as the script spells the line.
    fn budget_line() -> String {
        script()
            .lines()
            .find(|l| l.starts_with("TOOLCHAIN_BUDGET="))
            .unwrap()
            .to_owned()
    }

    #[test]
    fn the_apt_refresh_cannot_sit_on_the_budget() {
        // Seen on a real machine: with the resolver not answering,
        // `apt-get update` ran for the whole leg and nothing after it got
        // a turn. The refresh is read-only, so it is simply cut. Installs
        // are not: cutting dpkg mid-install would leave packages
        // half-configured, which no later boot can repair.
        let s = script();
        assert!(
            s.contains(
                "\n  timeout 900 apt-get update -qq >> /var/log/creance-toolchain.log 2>&1 || apt_update=failed\n"
            ),
            "{s}"
        );
        for l in s.lines().filter(|l| l.contains("apt-get install")) {
            assert!(!l.trim_start().starts_with("timeout "), "{l}");
        }
    }

    #[test]
    fn the_budget_leaves_room_inside_the_wait_of_the_provisioner() {
        // limactl gives a start ten minutes, and the boot and the lockdown
        // have to fit around the leg. A leg of 600s was tried on a real
        // machine: `limactl start` gave up while the guest was still
        // installing, and `up` failed over a guest that went on provisioning.
        let s = script_with(ToolchainBudget::LIMA);
        let budget: u64 = s
            .lines()
            .find(|l| l.starts_with("TOOLCHAIN_BUDGET="))
            .unwrap()
            .split('=')
            .nth(1)
            .unwrap()
            .parse()
            .unwrap();
        assert!(
            budget + 180 <= 600,
            "a leg of {budget}s leaves the boot and the lockdown less than three of the ten minutes"
        );
    }

    #[test]
    fn qemu_raises_the_budget_for_a_slow_host_link() {
        // 2026-12-25: the first boot spent 23 minutes in this leg on a slow
        // link; the 300s Lima budget cut it before Xvnc/openbox could land.
        // The QEMU wait is sized above the leg it starts.
        let s = script();
        assert!(
            s.contains("TOOLCHAIN_BUDGET=3600\n"),
            "QEMU keeps the slow-link budget"
        );
        assert!(
            s.contains("\n  timeout 900 apt-get update -qq"),
            "the read-only apt refresh gets its own longer bound"
        );
    }

    #[test]
    fn a_replay_adds_its_line_and_keeps_the_first_boot_s_log() {
        // S1: the log is the account of the only run that could install
        // anything. It used to be emptied on every boot, before the guard
        // ran, so one reboot erased the diagnosis of a half-finished guest.
        let s = script();
        let guard = "if [ -f /var/lib/creance-toolchain-done ] || [ -f /var/lib/creance-toolchain-incomplete ]; then\n";
        let start = s.find(guard).unwrap();
        let skip = s[start..].find("echo \"toolchain skipped").unwrap() + start;
        let skip_end = s[skip..].find('\n').unwrap() + skip + 1;
        let truncate = "  : >\"$TLLOG\" 2>/dev/null || true\n";
        let truncate_at = s
            .find(truncate)
            .expect("the log is started where the leg starts");
        let leg = s.find("leg=ok\n").unwrap();
        assert!(skip_end <= truncate_at && truncate_at < leg, "{s}");
        assert_eq!(
            s.matches(truncate).count(),
            1,
            "one place empties the log: {s}"
        );
        // And nothing else touches it: a line that names the log defines
        // it, appends to it, or is that one place.
        for l in s.lines().filter(|l| l.contains("\"$TLLOG\"")) {
            assert!(
                l.contains("TLLOG=/var/log/creance-toolchain.log")
                    || l.contains(">> \"$TLLOG\" 2>/dev/null || true")
                    || l.trim()
                        == r#"if ! timeout 15 sh -e <<'CREANCE_DESKTOP_SETUP' >> "$TLLOG" 2>&1"#
                    || l == truncate.trim_end_matches('\n'),
                "another line writes the log: {l}"
            );
        }
        // Executed: the guard's own lines, against a log that is there.
        let dir = std::env::temp_dir().join(format!("creance-replay-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let lib = dir.join("var/lib");
        std::fs::create_dir_all(&lib).unwrap();
        let log = lib.join("log");
        let block = format!(
            "TLLOG={}/var/lib/log\n{}\n{}else\n{truncate}fi\n",
            dir.display(),
            budget_line(),
            &s[start..skip_end],
        )
        .replace(
            "/var/lib/creance-toolchain",
            &format!("{}/var/lib/creance-toolchain", dir.display()),
        );
        let run = |stamp: Option<&str>, before: &str| -> String {
            let _ = std::fs::remove_file(lib.join("creance-toolchain-done"));
            let _ = std::fs::remove_file(lib.join("creance-toolchain-incomplete"));
            if let Some(stamp) = stamp {
                std::fs::write(lib.join(stamp), "").unwrap();
            }
            std::fs::write(&log, before).unwrap();
            let out = std::process::Command::new("/bin/sh")
                .arg("-e")
                .arg("-c")
                .arg(&block)
                .output()
                .unwrap();
            assert!(out.status.success(), "{:?}", out.stderr);
            std::fs::read_to_string(&log).unwrap()
        };
        // A first boot starts the log over.
        assert_eq!(run(None, "an interrupted earlier attempt\n"), "");
        // A replay appends its one line and touches nothing else.
        let replayed = run(
            Some("creance-toolchain-done"),
            "first boot: the account of the only run that could install\n",
        );
        let mut lines = replayed.lines();
        assert_eq!(
            lines.next(),
            Some("first boot: the account of the only run that could install")
        );
        assert!(
            lines.next().is_some_and(|l| l.starts_with(
                "toolchain skipped: the first-boot leg already ran (provision replay) 20"
            )),
            "{replayed}"
        );
        assert_eq!(lines.next(), None, "{replayed}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn first_boot_does_not_install_or_audit_an_optional_cli() {
        for budget in [ToolchainBudget::QEMU, ToolchainBudget::LIMA] {
            let s = script_with(budget);
            let leg = s.find("TOOLCHAIN_BUDGET=").unwrap();
            let end = s.find("touch /var/lib/creance-toolchain-done").unwrap();
            assert!(!s[leg..end].contains("claude"));
        }
    }

    #[test]
    fn desktop_install_is_private_unprivileged_and_does_not_modify_existing_images_on_replay() {
        let s = script();
        assert!(
            s.lines().any(|line| line.contains("apt-get install")
                && line
                    .split_ascii_whitespace()
                    .any(|arg| arg == "libxkbcommon-x11-0")
                && line.contains("mesa-vulkan-drivers")),
            "OpenCode dynamically loads X11 keyboard support"
        );
        let install = s
            .split("# Begin native desktop setup")
            .nth(1)
            .expect("guest desktop setup")
            .split("# End native desktop setup")
            .next()
            .unwrap();
        for fact in [
            "User=creance-desktop",
            "NoNewPrivileges=yes",
            "ProtectSystem=strict",
            "ProtectHome=yes",
            "SocketUser=dev0123abcd",
            "SocketMode=0600",
            "ListenStream=/run/creance-desktop.sock",
            "StateDirectory=creance-desktops",
            "RestrictSUIDSGID=yes",
            "RuntimeMaxSec=",
            "gpgv",
            "openssl",
            "usr/lib/chatgpt/ChatGPT",
            "usr/lib/claude-desktop/claude-desktop",
        ] {
            assert!(install.contains(fact), "missing {fact}");
        }
        for forbidden in [
            "--no-sandbox",
            "sudoers",
            "User=root",
            "0.0.0.0",
            "unprivileged_userns=0",
            "dpkg -i",
            "@{HOME}",
            "browser-engine",
        ] {
            assert!(!install.contains(forbidden), "unexpected {forbidden}");
        }
        // Keep the final firewall, restart and privilege-retirement sequence byte-exact.
        assert!(
            s.find("# End native desktop setup").unwrap()
                < s.find("systemctl restart egress-lock.service").unwrap()
        );
        assert!(install.contains(r#"if [ "$fresh_desktop" = yes ]; then"#));
        assert!(install.contains("timeout 15 sh -e"));
        assert_eq!(s.matches("fresh_desktop=yes").count(), 1);
        assert!(s.contains("else\nfresh_desktop=yes\n"));
        assert_eq!(install.matches("cat >").count(), 6);
        for expected in [
            r#"cat > "$dir/installer.py" <<'INSTALLER'"#,
            r#"cat > "$dir/trust.json" <<'TRUST'"#,
            r#"cat > "$dir/.request" <<'REQUEST'"#,
            "cat > /etc/apparmor.d/creance-desktops <<'DESKTOP_ARMOR'",
            "cat > /etc/systemd/system/creance-desktop.socket <<'SOCKET'",
            "cat > /etc/systemd/system/creance-desktop@.service <<'SERVICE'",
        ] {
            assert!(install.lines().any(|line| line == expected), "{expected}");
        }
        assert_eq!(install.matches("systemd/").count(), 4);
        assert_eq!(install.matches("userns,").count(), 2);
        assert!(install.contains("Requisite=egress-lock.service"));
        assert!(install.contains("After=egress-lock.service"));
        assert!(
            s.contains("libsecret-1-0")
                && s.contains("libtss2-esys")
                && s.contains("xdg-desktop-portal-gtk")
        );
    }

    #[test]
    fn browser_sandbox_profile_names_one_executable_and_one_capability() {
        // S3: Ubuntu 24.04 confines unprivileged user namespaces, and for
        // Chrome for Testing the setuid helper alone leaves it dying with
        // "No usable sandbox!". The profile grants that capability to that
        // one executable, and is written on every replay — so an existing
        // disk picks it up on its next boot, whether or not the browser leg
        // above got far enough.
        let s = script();
        let profile = s
            .split("<<'AAPROFILE'\n")
            .nth(1)
            .expect("sandbox profile heredoc");
        let profile = profile.split("\nAAPROFILE\n").next().unwrap();
        assert!(
            profile.contains(
                "profile creance-browser /usr/local/lib/creance-chrome/chrome flags=(unconfined) {"
            ),
            "{profile}"
        );
        // Nothing else is granted: the body is the one rule.
        let body = profile.split('{').nth(1).unwrap();
        let body = body.split('}').next().unwrap();
        assert_eq!(body.trim(), "userns,", "{profile}");
        assert_eq!(profile.matches("profile ").count(), 1, "{profile}");
        assert!(
            s.contains(
                "apparmor_parser -r /etc/apparmor.d/creance-browser >/dev/null 2>&1 || true"
            ),
            "{s}"
        );
        let leg_end = s.find("' || leg=cut\n").unwrap();
        let written = s
            .find("cat > /etc/apparmor.d/creance-browser <<'AAPROFILE'")
            .unwrap();
        let lockdown = s.find("systemctl restart egress-lock.service").unwrap();
        assert!(leg_end < written && written < lockdown, "{s}");
    }

    #[test]
    fn lockdown_leg_is_last_and_unskippable() {
        let s = script();
        let toolchain = s.find("TOOLCHAIN_BUDGET").expect("toolchain leg");
        let lockdown = s
            .find("systemctl restart egress-lock.service")
            .expect("runtime lockdown apply");
        assert!(
            toolchain < lockdown,
            "the contract section must come after the tolerant toolchain leg"
        );
        // The persistence artifacts land BEFORE the toolchain leg — an
        // interrupted provision still converges to a contained guest.
        let persist = s.find("/etc/iptables/rules.v4").expect("rules file");
        assert!(
            persist < toolchain,
            "rules.v4 must be written before the network-dependent leg"
        );
        let enable = s
            .find("systemctl enable egress-lock.service")
            .expect("unit enable");
        assert!(
            enable < toolchain,
            "the boot-replay unit must be enabled before the toolchain leg"
        );
        // No `|| true` on the policy flip itself — it must land or fail loud.
        let flip = s.find("systemctl restart egress-lock.service").unwrap();
        let rest = &s[flip..];
        let line_end = rest.find('\n').unwrap();
        assert!(!rest[..line_end].contains("|| true"));
    }

    #[test]
    fn armed_stamp_is_root_written_from_live_rules() {
        // F-082/F-083/F-087: the unprivileged up-gate reads
        // /run/egress-armed; it must be produced by the unit (root)
        // from the LIVE ruleset — not by any path the guest user
        // controls. Exact line: a `;`/`|` append on ExecStartPost
        // (STAMPr) or a comment on the restart leg must fail these.
        let s = script();
        assert!(
            s.contains("ExecStartPost=/bin/sh -c '/usr/sbin/iptables-save -t filter | /usr/bin/grep -E \"^:OUTPUT|^-A OUTPUT\" > /run/egress-armed'\n"),
            "{s}"
        );
        // The apply leg goes through the unit, uncommented — the stamp
        // is written by the same code path that runs at every later boot.
        assert!(
            s.contains("\nsystemctl restart egress-lock.service\n"),
            "{s}"
        );
        // F-091/F-093/F-095: the ExecStartPost stamp write is the ONLY
        // occurrence of the stamp path in the whole script — a second,
        // forged write (`>`, `>>`, `>/run`, `| tee`, a smuggled line)
        // adds an occurrence and fails this regardless of spelling.
        // `egress-armed` alone (no /run/ prefix) catches an alternate
        // spelling of the SAME path (/run/./egress-armed, /run//…).
        // 0.7.24: the toolchain replay guard moved off the tmpfs stamp
        // (its effectiveness depended on undeclared boot ordering) onto
        // the persistent /var/lib/creance-toolchain-done — the count is
        // back to 1: the unit's write alone.
        assert_eq!(s.matches("/run/egress-armed").count(), 1, "{s}");
        assert_eq!(s.matches("egress-armed").count(), 1, "{s}");
        assert!(
            s.contains("[ -f /var/lib/creance-toolchain-done ]"),
            "the toolchain leg skips on provision replays (M-A3)"
        );
        assert_eq!(
            s.matches("creance-toolchain-done").count(),
            2,
            "guard read + completion write — no third spelling, {s}"
        );
        assert!(
            s.contains("touch /var/lib/creance-toolchain-done"),
            "the stamp lands only after the leg completes"
        );
        let guard_pos = s.find("[ -f /var/lib/creance-toolchain-done ]").unwrap();
        let touch_pos = s.find("touch /var/lib/creance-toolchain-done").unwrap();
        assert!(
            guard_pos < touch_pos,
            "guard must precede the completion write, {s}"
        );
        // M-A6: pre-fix guests carry the injected proxy spellings in
        // /etc/environment; the scrub must run unconditionally — i.e.
        // OUTSIDE the replay guard's else-branch — or stale guests
        // never converge. The bare-word form keeps the pin immune to
        // a quote-reshuffled spelling.
        assert!(
            s.contains("sed -i -E '/^(http|https|ftp|all|no)_proxy=/Id' /etc/environment"),
            "{s}"
        );
        let scrub = s.find("/etc/environment").unwrap();
        let guard = s.find("[ -f /var/lib/creance-toolchain-done ]").unwrap();
        assert!(scrub < guard, "scrub must precede the toolchain leg, {s}");
        // F-095+F-097/NC-UNIT+ESPsp+STAMPq: exactly one ExecStartPost
        // under ANY spelling — systemd accepts `=` flanked by blanks
        // (`ExecStartPost = …` executes, verified on systemd 249) and
        // a forged stamp write can hide behind quote-splitted words
        // (`egress-"armed"`). The bare keyword count catches all of it:
        // a second post line, spaced or quoted, is count 2.
        assert_eq!(s.matches("ExecStartPost").count(), 1, "{s}");
        // F-114/F-115: heredoc spans — every `<<'TAG'` opener must
        // close at a bare TAG line; lines inside a span are heredoc
        // BODY, not executed shell. The cat/enable pins below must sit
        // OUTSIDE every span: a `: <<'X'` wrapper or an unterminated
        // heredoc swallows them while every count and `sh -n` stays
        // green.
        let mut spans: Vec<(usize, usize)> = Vec::new();
        for (li, l) in s.lines().enumerate() {
            if let Some(pos) = l.find("<<") {
                let tag: String = l[pos + 2..]
                    .trim_start_matches('\'')
                    .chars()
                    .take_while(|c| c.is_alphanumeric() || *c == '_')
                    .collect();
                assert!(!tag.is_empty(), "unparseable heredoc at line {li}: {l}");
                // F-120: POSIX `<<` accepts only a terminator line
                // byte-equal to the tag (no leading whitespace — `<<-`
                // strips tabs alone). A trimmed compare would close
                // the span on ` SKIPRULES` while dash keeps reading
                // to EOF, swallowing every pinned line after it.
                let end = s
                    .lines()
                    .enumerate()
                    .skip(li + 1)
                    .find(|(_, x)| *x == tag)
                    .map(|(i, _)| i)
                    .unwrap_or_else(|| panic!("unterminated heredoc {tag} at line {li}"));
                spans.push((li, end));
            }
        }
        let inside_span = |li: usize| spans.iter().any(|&(a, b)| li > a && li <= b);
        let line_idx = |needle: &str| {
            s.lines()
                .position(|l| l.trim() == needle)
                .unwrap_or_else(|| panic!("missing line: {needle}"))
        };
        // The three cat lines and the enable line are FULL-line literal
        // pins — quote-split paths (`system""d`, `cat >"…"`), trailing
        // args, comments or a `cd`-into-dir relative write all fail.
        for needle in [
            "cat > /etc/profile.d/session-env.sh <<'SESSENV'",
            "cat > /etc/iptables/rules.v4 <<'EGRESSRULES'",
            "cat > /etc/systemd/system/egress-lock.service <<'LOCKUNIT'",
            "cat > /usr/local/bin/creance-oauth <<'OAUTHCHAN'",
            "cat > /usr/local/bin/creance-call <<'PLGCALL'",
            "cat > /etc/systemd/user/creance-wire.service <<'WIREUNIT'",
            "cat > /etc/systemd/user/creance-gatewire.service <<'GATEWIREUNIT'",
            "cat > /etc/apparmor.d/creance-browser <<'AAPROFILE'",
            "apparmor_parser -r /etc/apparmor.d/creance-browser >/dev/null 2>&1 || true",
            "systemctl enable egress-lock.service >/dev/null",
            "systemctl daemon-reload",
            "systemctl restart egress-lock.service",
            "systemctl try-restart creance-egress.service >/dev/null 2>&1 || true",
            "systemctl disable creance-sshwire.service >/dev/null 2>&1 || true",
            "systemctl stop creance-sshwire.service >/dev/null 2>&1 || true",
            "systemctl reset-failed creance-sshwire.service >/dev/null 2>&1 || true",
            "systemctl reset-failed lima-guestagent.service >/dev/null 2>&1 || true",
            "systemctl start lima-guestagent.service >/dev/null 2>&1 || true",
        ] {
            let li = line_idx(needle);
            assert!(
                !inside_span(li),
                "{needle} is inside a heredoc — never executed"
            );
        }
        // F-121: all textual pins run on a QUOTE-MERGED copy — sh
        // concatenates adjacent quoted segments, so `system""d`,
        // `egress-""lock` and `cat >"…"` only differ on the surface.
        let norm: String = s.chars().filter(|c| *c != '\'' && *c != '"').collect();
        assert_eq!(
            norm.matches("cat >").count(),
            17 + 6,
            "原生桌面的程序、请求、信任材料、AppArmor、socket 与 service 六处 + 原基础文件 + creance-egress 四件（0.9.4）+ DNS drop-in 两件 + sshwire/needrestart 两件 + 浏览器沙箱 AppArmor 一件 + 通道归属的 sshd 一件；浏览器指纹扩展两件已随 JS 注入移除——{s}"
        );
        // Navigation/side-write verbs are banned outright: a `cd` into
        // the unit dir plus a relative `cat > x` writes a second unit
        // without touching the counts; `tee`/`dd` spellings bypass
        // `cat` counting the same way. F-120/F-121: `exec` replaces the
        // shell, `false` trips `set -e`, `&& exit`/`|| exit` terminate
        // early, and env/command prefixes or absolute paths dodge
        // line-start matching — all banned as tokens anywhere on a
        // non-span line.
        // The `sh -c '…'` toolchain block is an inner-shell span:
        // `exit`/`false` inside it aborts only the inner sh (caught by
        // `|| true`), and its lines legitimately use install/mv/apt.
        // Everything between the opener and the closing `' || true`
        // is exempt from the verb token ban below.
        let inner_open = s
            .lines()
            .position(|l| l.trim_end().ends_with("sh -c '"))
            .expect("toolchain inner block");
        let inner_close = s
            .lines()
            .enumerate()
            .skip(inner_open + 1)
            .find(|(_, l)| l.trim_start().starts_with('\''))
            .map(|(i, _)| i)
            .expect("inner block close");
        let banned_tokens = [
            "cd", "pushd", "popd", "builtin", "eval", "tee", "dd", "exit", "return", "exec",
            "false", "xargs", "install", "cp", "chroot", "setsid", "nohup", "sudo", "su", "source",
            "wait", "trap", "kill", "mv", "ln", "chmod", "chown", "mkfifo", "mktemp", "unlink",
            "rmdir",
        ];
        for (li, l) in s.lines().enumerate() {
            if inside_span(li)
                || (li > inner_open && li < inner_close)
                || l.trim_start().starts_with('#')
            {
                continue;
            }
            let ln: String = l.chars().filter(|c| *c != '\'' && *c != '"').collect();
            assert!(
                !ln.trim_start().starts_with('/'),
                "absolute-path command: {l}"
            );
            for starter in ["env ", "command ", "nice ", "sudo ", "export PATH", "PATH="] {
                assert!(
                    !ln.trim_start().starts_with(starter),
                    "prefix-wrapped command: {l}"
                );
            }
            for tok in ln.split(|c: char| !(c.is_alphanumeric() || c == '_')) {
                assert!(
                    !banned_tokens.contains(&tok),
                    "banned verb token in script line {li}: {l}"
                );
            }
        }
        // Every line MENTIONING `systemctl` or `egress-lock` (not just
        // line-start) must normalize to one of the literals — a
        // `/bin/systemctl disable` or an `env systemctl …` prefix and a
        // quote-split unit name all fail here.
        for l in s.lines().map(str::trim) {
            let ln: String = l.chars().filter(|c| *c != '\'' && *c != '"').collect();
            if ln.contains("systemctl") {
                assert!(
                    [
                        "systemctl daemon-reload",
                        "systemctl enable egress-lock.service >/dev/null",
                        "systemctl restart egress-lock.service",
                        "systemctl --global enable creance-wire.service",
                        "systemctl --global enable creance-gatewire.service",
                        "systemctl enable creance-sshwire.service >/dev/null",
                        "systemctl enable --now creance-egress.path >/dev/null",
                        "systemctl enable --now creance-desktop.socket",
                        "systemctl restart systemd-networkd",
                        "systemctl restart systemd-resolved",
                        "systemctl reload ssh.service >/dev/null 2>&1 || true",
                        "systemctl try-restart creance-egress.service >/dev/null 2>&1 || true",
                        "systemctl disable creance-sshwire.service >/dev/null 2>&1 || true",
                        "systemctl stop creance-sshwire.service >/dev/null 2>&1 || true",
                        "systemctl reset-failed creance-sshwire.service >/dev/null 2>&1 || true",
                        "systemctl reset-failed lima-guestagent.service >/dev/null 2>&1 || true",
                        "systemctl start lima-guestagent.service >/dev/null 2>&1 || true"
                    ]
                    .contains(&ln.as_str()),
                    "unexpected systemctl line: {l}"
                );
            }
            if ln.contains("egress-lock") {
                assert!(
                    [
                        "cat > /etc/systemd/system/egress-lock.service <<LOCKUNIT",
                        "Requisite=egress-lock.service",
                        "After=egress-lock.service",
                        "systemctl enable egress-lock.service >/dev/null",
                        "systemctl restart egress-lock.service"
                    ]
                    .contains(&ln.as_str()),
                    "unexpected egress-lock line: {l}"
                );
            }
        }
        assert_eq!(
            norm.matches("systemd/").count(),
            15 + 4,
            "Two desktop units each check then create their own path. DNS drop-ins add /run+mkdir+cat systemd/ paths (0.9.4 TUN 接管 + no-NIC global resolver); M-094 adds one (EGRESSPATH_UNIT var)—{s}"
        );
        // F-096/F-098: the rules.v4 heredoc is checked STRUCTURALLY AND
        // EXECUTED. Structure: the `cat >` line is exactly the literal
        // (no `if`/`&&` prefix can mask it), exactly two lines mention
        // EGRESSRULES (open + bare terminator — a whitespace-prefixed
        // extra terminator line bumps the count), body byte-exact vs
        // rules_v4_text.
        let cat_line = s
            .lines()
            .find(|l| l.contains("cat > /etc/iptables/rules.v4"))
            .expect("rules.v4 cat line");
        assert_eq!(cat_line, "cat > /etc/iptables/rules.v4 <<'EGRESSRULES'");
        assert_eq!(
            s.lines().filter(|l| l.contains("EGRESSRULES")).count(),
            2,
            "{s}"
        );
        let open = s.find("<<'EGRESSRULES'\n").expect("heredoc open") + "<<'EGRESSRULES'\n".len();
        let term = s[open..]
            .find("\nEGRESSRULES\n")
            .expect("heredoc terminator");
        assert_eq!(
            &s[open..open + term + 1],
            &rules_v4_text(&["10.0.2.2", "10.0.2.3"]),
            "rules.v4 heredoc body must be the renderer's own bytes"
        );
        // Executed second line: run the segment — heredoc PLUS whatever
        // line follows the terminator — under `sh -e` in a temp dir.
        // A stray terminator-shaped line after `EGRESSRULES` (the
        // v0.6.18 brick, whitespace variants included) runs as a
        // command → RC=127; a wrapped `if false …`/`fi` tail breaks the
        // syntax. The byte-exact body assert covers CONTENT; this
        // covers the ENVELOPE.
        let seg_start = s.find("cat > /etc/iptables/rules.v4").unwrap();
        let term_end =
            seg_start + s[seg_start..].find("\nEGRESSRULES\n").unwrap() + "\nEGRESSRULES\n".len();
        let seg_end = s[term_end..]
            .find('\n')
            .map(|i| term_end + i + 1)
            .unwrap_or(s.len());
        // F-108: the cat line must also be TOP-LEVEL — a wrapper opened
        // before it (`if false; then`, `: <<'SKIPRULES'`) closes after
        // the segment and never enters the executed slice. `sh -n` on
        // the prefix+`exit 0` fails on any unclosed construct, and
        // `sh -n` on the whole script catches unbalanced `fi`/EOF.
        let prefix_ok = std::process::Command::new("sh")
            .arg("-nc")
            .arg(format!("{}\nexit 0\n", &s[..seg_start]))
            .status()
            .unwrap()
            .success();
        assert!(prefix_ok, "bootstrap prefix must be top-level shell");
        let whole_ok = std::process::Command::new("sh")
            .arg("-nc")
            .arg(&s)
            .status()
            .unwrap()
            .success();
        assert!(whole_ok, "rendered bootstrap must be balanced shell");
        let dir = std::env::temp_dir().join(format!("creance-heredoc-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let target = dir.join("rules.v4");
        let segment =
            s[seg_start..seg_end].replace("/etc/iptables/rules.v4", target.to_str().unwrap());
        let status = std::process::Command::new("sh")
            .arg("-ec")
            .arg(&segment)
            .status()
            .unwrap();
        assert!(
            status.success(),
            "heredoc segment must execute clean: {segment}"
        );
        assert_eq!(
            std::fs::read_to_string(&target).unwrap(),
            rules_v4_text(&["10.0.2.2", "10.0.2.3"]),
            "executed heredoc must write the renderer's bytes"
        );
        let _ = std::fs::remove_dir_all(&dir);
        // ...and the tail after the apply leg is byte-exact — any
        // injected netfilter touch (`iptables -P`, `nft flush`,
        // another stamp write) changes the bytes and fails this.
        let apply = s.find("systemctl restart egress-lock.service").unwrap();
        let expected_tail = concat!(
            "systemctl restart egress-lock.service\n",
            "# F-144: on a restart the egress core is already running when this replay\n",
            "# begins — creance-egress.path fires at boot because ~/.creance-wire\n",
            "# survives the session — and the networkd restart above has just wiped the\n",
            "# TUN rules it built, with nothing left to rebuild them. Restart it once\n",
            "# more here so its rules land after the replay. On a first boot there is no\n",
            "# material and no running core: try-restart does nothing.\n",
            "systemctl try-restart creance-egress.service >/dev/null 2>&1 || true\n",
            "\n",
            "# 020 PRIVILEGE RETIREMENT — cloud-init unconditionally grants the guest\n",
            "# user sudo (NOPASSWD, or a random password parked in ~/password when\n",
            "# passwordlessSudo is false). The enforcement plane is only as strong as\n",
            "# the weakest privilege path, so the grant dies here: without it the\n",
            "# firewall above cannot be lifted from inside the guest.\n",
            "SUDOERS=/etc/sudoers.d/90-cloud-init-users\n",
            "[ -f \"$SUDOERS\" ] && sed -i '\\#^dev0123abcd #d' \"$SUDOERS\" || true\n",
            "passwd -l dev0123abcd 2>/dev/null || true\n",
            "GUEST_HOME=$(getent passwd dev0123abcd | cut -d: -f6)\n",
            "[ -n \"$GUEST_HOME\" ] && rm -f \"$GUEST_HOME/password\" || true\n",
        );
        assert_eq!(&s[apply..], expected_tail, "{s}");
        assert_eq!(
            s.matches("nodejs.org/dist/v22.14.0/node-v22.14.0-linux")
                .count(),
            1,
            "{s}"
        );
    }

    #[test]
    fn bootstrap_executes_the_lockdown_leg_for_real() {
        for scenario in ["socket-failure", "account-conflict", "fresh", "replay"] {
            run_bootstrap(scenario);
        }
    }

    fn run_bootstrap(scenario: &str) {
        // F-120/F-121: no text pin can prove a line RUNS — `exec true`,
        // `exit`, a bare `false` under `set -e`, or a heredoc whose
        // terminator is whitespace-indented (POSIX `<<` wants a
        // byte-equal line) all kill the lockdown while every count
        // stays green. Execute the rendered script under real `sh -e`
        // in a stub root: absolute paths rewritten to a temp dir,
        // systemctl and friends stubbed behind it. The lockdown
        // artifacts and the systemctl call set are then asserted —
        // an early exit of ANY spelling leaves them unwritten.
        let s = script();
        let stub = std::env::temp_dir().join(format!("creance-bootexec-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&stub);
        let root = stub.to_str().unwrap().to_string();
        // Stub commands live at $STUB/bin — the `/bin/` rewrite makes
        // absolute-path calls (`/bin/systemctl disable`) hit them too.
        for (name, body) in [
            (
                "systemctl",
                format!(
                    r#"echo "$@" >> {root}/systemctl.log
if [ "$*" = "enable --now creance-desktop.socket" ]; then
    [ "$SCENARIO" != socket-failure ] && [ ! -e {root}/usr/local/lib/creance-desktop/request ]
fi
"#
                ),
            ),
            ("useradd", format!("echo \"$@\" >> {root}/useradd.log\n")),
            ("usermod", "exit 0\n".to_string()),
            ("sshd", "exit 1\n".to_string()),
            (
                "apparmor_parser",
                format!("echo \"$@\" >> {root}/armor.log\n"),
            ),
            // Execute only the guest setup, even on hosts without GNU timeout.
            (
                "timeout",
                "[ \"$1\" = 15 ] || exit 124\nshift\nexec \"$@\"\n".to_string(),
            ),
            ("hostnamectl", "exit 0\n".to_string()),
            ("locale-gen", "exit 0\n".to_string()),
            ("update-locale", "exit 0\n".to_string()),
            ("sysctl", "exit 0\n".to_string()),
            ("apt-get", "exit 0\n".to_string()),
            ("apt", "exit 0\n".to_string()),
            ("dpkg", "exit 0\n".to_string()),
            ("curl", "exit 22\n".to_string()),
            ("passwd", "exit 0\n".to_string()),
            ("iptables-restore", "exit 0\n".to_string()),
            ("ip", "exit 0\n".to_string()),
            ("mount", "exit 0\n".to_string()),
            // the unit's ExecStartPost calls these by absolute path
            // inside $STUB/{usr,bin}: iptables-save replays the rules
            // file the bootstrap wrote; grep delegates to the real one.
            (
                "usr/sbin/iptables-save",
                format!("exec cat {root}/etc/iptables/rules.v4\n"),
            ),
            ("usr/bin/grep", "exec /usr/bin/grep \"$@\"\n".to_string()),
            (
                "getent",
                format!(
                    r#"if [ "$2" = creance-desktop ] && [ "$SCENARIO" != account-conflict ]; then exit 2; fi
echo "$2:x:1000:1000::{root}/home/$2:/bin/sh"
"#
                ),
            ),
        ] {
            let p = if name.contains('/') {
                stub.join(name)
            } else {
                stub.join("bin").join(name)
            };
            std::fs::create_dir_all(p.parent().unwrap()).unwrap();
            std::fs::write(&p, format!("#!/bin/sh\n{body}")).unwrap();
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
            }
        }
        // Single left-to-right pass: replacement text itself contains
        // `/usr/`, `/sbin/`, `/bin/` — sequential .replace() calls
        // would rewrite inside the injected stub paths.
        const DIRS: [&str; 9] = [
            "/tmp/", "/etc/", "/var/", "/run/", "/usr/", "/home/", "/bin/", "/sbin/", "/proc/",
        ];
        let mut rewritten = String::with_capacity(s.len());
        let mut rest = s.as_str();
        while let Some((pos, dir)) = DIRS
            .iter()
            .filter_map(|d| {
                rest.match_indices(d).find_map(|(p, _)| {
                    // Only a dir at a token boundary is an absolute path:
                    // `/bin/` inside `/usr/local/bin` is part of a longer
                    // path already rewritten at `/usr/`, not a new root.
                    let b = if p == 0 {
                        None
                    } else {
                        rest.as_bytes().get(p - 1).copied()
                    };
                    match b {
                        None | Some(b' ') | Some(b'\t') | Some(b'"') | Some(b'\'') | Some(b'>')
                        | Some(b'=') | Some(b';') | Some(b'|') | Some(b'&') | Some(b'(')
                        | Some(b':') | Some(b'`') => Some((p, *d)),
                        _ => None,
                    }
                })
            })
            .min_by_key(|(p, _)| *p)
        {
            rewritten.push_str(&rest[..pos]);
            rewritten.push_str(&root);
            rewritten.push_str(dir);
            rest = &rest[pos + dir.len()..];
        }
        rewritten.push_str(rest);
        for d in [
            "etc/profile.d",
            "etc/sysctl.d",
            "etc/systemd/system",
            "var/log",
            "var/lib",
            "tmp",
            "usr/local/bin",
            "usr/local/lib",
            "proc/sys/kernel",
            "run",
            "home",
        ] {
            std::fs::create_dir_all(stub.join(d)).unwrap();
        }
        std::fs::write(
            stub.join("proc/sys/kernel/apparmor_restrict_unprivileged_userns"),
            "1\n",
        )
        .unwrap();
        if scenario == "replay" {
            std::fs::write(stub.join("var/lib/creance-toolchain-incomplete"), "old\n").unwrap();
        }
        let script_path = stub.join("bootstrap.sh");
        std::fs::write(&script_path, &rewritten).unwrap();
        let out = std::process::Command::new("sh")
            .arg("-e")
            .arg(&script_path)
            .env("HOME", stub.join("home"))
            .env("SCENARIO", scenario)
            .env(
                "PATH",
                format!("{}/bin:{}", root, std::env::var("PATH").unwrap()),
            )
            .output()
            .unwrap();
        assert!(
            out.status.success(),
            "bootstrap aborted under sh -e (rc={:?}): {}",
            out.status.code(),
            String::from_utf8_lossy(&out.stderr)
        );
        assert_eq!(
            std::fs::read_to_string(stub.join("etc/iptables/rules.v4"))
                .expect("rules.v4 was never written — the script died before the cat"),
            rules_v4_text(&["10.0.2.2", "10.0.2.3"]),
        );
        let mut units: Vec<String> = std::fs::read_dir(stub.join("etc/systemd/system"))
            .unwrap()
            .map(|e| e.unwrap().file_name().to_string_lossy().into_owned())
            .collect();
        units.sort();
        let mut expected_units = vec![
            "creance-egress.path",
            "creance-egress.service",
            "creance-sshwire.service",
            "egress-lock.service",
        ];
        let created = matches!(scenario, "fresh" | "socket-failure");
        let failed = matches!(scenario, "account-conflict" | "socket-failure");
        let dir = stub.join("usr/local/lib/creance-desktop");
        let read = |name: &str| {
            std::fs::read_to_string(stub.join(name))
                .unwrap()
                .replace(&root, "")
        };
        assert_eq!(
            dir.join("request").exists(),
            scenario == "fresh",
            "{scenario}"
        );
        assert_eq!(
            read("var/log/creance-toolchain.log").contains("desktop installer unavailable"),
            failed,
            "{scenario}"
        );
        assert_eq!(
            String::from_utf8_lossy(&out.stderr).contains("desktop installer unavailable"),
            failed,
            "{scenario}"
        );
        assert_eq!(dir.exists(), created);
        assert_eq!(stub.join("useradd.log").exists(), created);
        if created {
            expected_units.extend(["creance-desktop.socket", "creance-desktop@.service"]);
            expected_units.sort();
            assert!(read("armor.log").contains("-r /etc/apparmor.d/creance-desktops"));
            assert_eq!(
                read("usr/local/lib/creance-desktop/installer.py").trim_end(),
                include_str!("desktop/installer.py").trim_end()
            );
            assert_eq!(
                read("usr/local/lib/creance-desktop/trust.json").trim_end(),
                include_str!("desktop/trust.json").trim_end()
            );
            assert!(
                read("etc/systemd/system/creance-desktop.socket")
                    .contains("SocketUser=dev0123abcd\nSocketMode=0600\nAccept=yes\n")
            );
            let unit = read("etc/systemd/system/creance-desktop@.service");
            assert!(
                unit.contains("ConditionFileIsExecutable=/usr/local/lib/creance-desktop/request\n")
            );
            assert!(unit.contains(
                "ExecStart=/usr/bin/python3 -IB /usr/local/lib/creance-desktop/installer.py\n"
            ));
        }
        if scenario == "fresh" {
            assert_eq!(
                read("usr/local/lib/creance-desktop/request").trim_end(),
                include_str!("desktop/request").trim_end()
            );
            #[cfg(unix)]
            {
                use std::os::unix::fs::PermissionsExt;
                assert_eq!(
                    dir.join("request").metadata().unwrap().permissions().mode() & 0o777,
                    0o755
                );
            }
        }
        assert_eq!(units, expected_units, "{scenario}");
        assert!(
            stub.join("etc/profile.d/session-env.sh").exists(),
            "session-env never written"
        );
        assert!(
            stub.join("etc/sysctl.d/99-creance-noipv6.conf").exists(),
            "no-ipv6 drop-in never written"
        );
        let calls = std::fs::read_to_string(stub.join("systemctl.log"))
            .expect("systemctl was never invoked");
        let mut expected_calls = vec![
            "daemon-reload",
            "enable egress-lock.service",
            "--global enable creance-wire.service",
            "--global enable creance-gatewire.service",
            "enable creance-sshwire.service",
            "restart systemd-networkd",
            "restart systemd-resolved",
            "daemon-reload",
            "enable --now creance-egress.path",
        ];
        if created {
            expected_calls.extend(["daemon-reload", "enable --now creance-desktop.socket"]);
        }
        expected_calls.extend([
            "restart egress-lock.service",
            "try-restart creance-egress.service",
        ]);
        assert_eq!(
            calls.lines().collect::<Vec<_>>(),
            expected_calls,
            "{scenario}"
        );
        // The systemctl stub can't run systemd, so ExecStartPost never
        // fired in the pass above — execute the unit's literal stamp
        // line against the same stub root: iptables-save replays the
        // written rules.v4, grep delegates to the real binary, and the
        // stamp must materialize with exactly the OUTPUT rules the
        // privileged probe reads back.
        let unit =
            std::fs::read_to_string(stub.join("etc/systemd/system/egress-lock.service")).unwrap();
        let post = unit
            .lines()
            .find(|l| l.starts_with("ExecStartPost="))
            .expect("unit has no ExecStartPost stamp line");
        // The unit on disk already carries $STUB paths — the script-
        // level rewrite hit the heredoc body too. Split on ` -c '`
        // rather than a literal /bin/sh prefix.
        let inner = post
            .split_once(" -c '")
            .and_then(|(_, c)| c.strip_suffix('\''))
            .expect("ExecStartPost is not the `sh -c '…'` form");
        let stamp = std::process::Command::new("sh")
            .arg("-c")
            .arg(inner)
            .output()
            .unwrap();
        assert!(
            stamp.status.success(),
            "ExecStartPost stamp line failed: {}",
            String::from_utf8_lossy(&stamp.stderr)
        );
        let want: String = rules_v4_text(&["10.0.2.2", "10.0.2.3"])
            .lines()
            .filter(|l| l.starts_with(":OUTPUT") || l.starts_with("-A OUTPUT"))
            .map(|l| format!("{l}\n"))
            .collect();
        assert_eq!(
            std::fs::read_to_string(stub.join("run/egress-armed"))
                .expect("the stamp was never written"),
            want,
        );
        let _ = std::fs::remove_dir_all(&stub);
    }

    #[test]
    fn gatewire_arms_only_on_the_vsock_path() {
        // M-A4: `~/.creance-gate` lands on EVERY backend (the ssh -R
        // fallback needs port+token for creance-call too), so it alone
        // cannot arm the forwarder — linger makes ConditionPathExists
        // re-fire at every boot, and on macOS/vsock-less hosts socat
        // would race the gatebridge ssh -R for the port (F-A1's shape).
        // `.creance-vsock` is the daemon-pushed marker that exists only
        // where the control plane is actually on vsock.
        let s = script();
        let unit = s
            .split("GATEWIREUNIT")
            .nth(1)
            .expect("gatewire unit heredoc");
        assert!(
            unit.contains("ConditionPathExists=%h/.creance-gate")
                && unit.contains("ConditionPathExists=%h/.creance-vsock"),
            "gatewire must require BOTH the credentials and the vsock marker: {unit}"
        );
        // And the data-plane forwarder keeps its own predicate.
        let wire = s.split("WIREUNIT").nth(1).expect("wire unit heredoc");
        assert!(
            wire.contains("ConditionPathExists=%h/.creance-wire"),
            "{wire}"
        );

        assert!(
            s.contains("cat > /etc/systemd/system/creance-sshwire.service"),
            "sshwire must be a boot-time system unit, not login-dependent"
        );
        let sshwire = s.split("SSHWIREUNIT").nth(1).expect("sshwire unit heredoc");
        assert!(
            sshwire.contains("ConditionPathExists=/dev/vsock")
                && sshwire.contains("ConditionPathExists=!/usr/local/bin/lima-guestagent")
                && sshwire.contains("VSOCK-LISTEN:2222")
                && sshwire.contains("TCP:127.0.0.1:22")
                && sshwire.contains("WantedBy=multi-user.target")
                && sshwire.contains("User=dev0123abcd")
                && sshwire.contains("NoNewPrivileges=true"),
            "sshwire must only expose sshd over vsock, and never on a Lima guest: {sshwire}"
        );
        assert!(
            s.contains("/etc/systemd/resolved.conf.d/creance-dns.conf") && s.contains("Domains=~."),
            "the no-NIC resolver bootstrap must not depend on a physical link"
        );
        assert!(
            s.contains("/etc/needrestart/conf.d/creance-sshwire.conf")
                && s.contains("$nrconf{override_rc}{qr(^creance-sshwire)} = 0;"),
            "needrestart must defer the ssh control forwarder"
        );
    }

    #[test]
    fn egress_paths_resolve_the_real_home_not_a_literal() {
        // M-094 (live catch on Lima): the real guest home on Lima is
        // /home/<user>.guest — the bare /home/<user> spelling does not
        // exist, so a hardcoded watcher path never fires and the egress
        // core stays inactive forever. QEMU has the standard layout,
        // which is why the Linux CI chain looked green. Both consumers
        // must resolve the passwd-authoritative home: the runner via
        // $HOME (systemd sets it for User= units), the system-level
        // .path unit via the getent+sed rewrite BEFORE daemon-reload.
        let s = script();
        assert!(
            s.contains("WIREFILE=\"$HOME/.creance-wire\""),
            "runner must use $HOME, not a literal: {s}"
        );
        assert!(
            !s.contains("WIREFILE=/home/"),
            "literal home path in the runner: {s}"
        );
        assert!(
            s.contains("sed -i.bak \"s|/home/dev0123abcd|$GUEST_HOME|g\" \"$EGRESSPATH_UNIT\""),
            "watcher unit must be rewritten to the resolved home: {s}"
        );
        // Ordering: the rewrite lands before the reload that first
        // activates the path unit — after it, boot one watches dead air.
        let sed = s.find("sed -i.bak \"s|/home/dev0123abcd").unwrap();
        let reload = s
            .find("systemctl daemon-reload\nsystemctl enable --now creance-egress.path")
            .unwrap();
        assert!(sed < reload, "rewrite must precede activation: {s}");
    }

    #[test]
    fn qemu_inner_arch_variable_survives() {
        // F-055: ARCH is an INNER-script variable — the URL must expand it
        // inside the toolchain block (heredoc), never through a cross-quote
        // `'"$ARCH"'` (the outer shell never defined it: empty URL segment).
        let s = script();
        assert!(
            s.contains("linux-$ARCH.tar.gz"),
            "the tarball URL consumes the inner ARCH"
        );
        assert!(
            !s.contains(&format!("'\"{}", "$ARCH")),
            "no cross-quote expansion of inner variables"
        );
    }

    #[test]
    fn single_quotes_stay_paired_for_the_sh_c_wrapper() {
        // The bootstrap rides cloud-init as ["sh", "-c", script]: a lone
        // apostrophe inside a comment closed the wrapper early and dash
        // aborted the whole leg in one second (live lesson — the guest
        // came up toolchain-less behind a green cloud-init "done").
        // The deliberate cross-quoting pairs ("'"$VAR"'") are fine; a
        // stray unpaired quote is not. Parity must hold.
        let s = script();
        assert_eq!(
            s.matches('\'').count() % 2,
            0,
            "unpaired single quote would close the sh -c wrapper"
        );
    }

    #[test]
    fn node_download_precedes_apt() {
        // The live-machine lesson: a slow apt mirror ate the whole toolchain
        // budget before the (fast) pinned node download ever ran. The
        // zero-dependency download now runs first, apt is the fallback.
        let s = script();
        let node = s
            .find("node-v22.14.0-linux-$ARCH.tar.gz")
            .expect("pinned node download present");
        let apt = s.find("apt-get update").expect("apt leg present");
        assert!(node < apt, "node download must precede apt");
        assert!(
            s.contains("[ -x /usr/local/bin/node ] ||"),
            "apt node install is a fallback, not the primary"
        );
        let fallback = s
            .find("node fallback $node_fallback")
            .expect("fallback marker");
        let extras = s.find("git socat xz-utils").expect("base extras");
        assert!(
            fallback < extras,
            "the node fallback must precede the base extras"
        );
    }

    #[test]
    fn browser_surface_is_real_and_self_consistent() {
        // Mutation pins: the browser must not load a JS fingerprint-extension
        // at all; the real X display carries the stable screen answer instead.
        let s = script();
        assert!(!s.contains("--load-extension=/usr/local/share/creance-fp"));
        assert!(!s.contains("match_origin_as_fallback"));
        assert!(!s.contains("__INJECTJS__"));
        let device = crate::deviceprofile::DeviceProfile::derive("dev0123abcd");
        assert!(
            s.contains(&format!(
                "-geometry {}x{}",
                device.screen_width, device.screen_height
            )),
            "Xvnc geometry must follow the device profile"
        );
        assert!(
            !s.contains("-geometry 1280x800"),
            "fixed geometry must be gone"
        );
        assert!(
            !s.contains("--no-sandbox"),
            "browser sandbox must stay enabled"
        );
        assert!(
            s.contains("chmod 4755 /usr/local/lib/creance-chrome/chrome_sandbox"),
            "the CfT sandbox helper must be setuid root"
        );
        assert!(
            s.contains("fonts-liberation"),
            "fonts must ride the toolchain"
        );
    }

    #[test]
    fn display_packages_retry_downloads_only_and_never_replay_dpkg() {
        let s = script();
        let start = s.find("# Guest display build.").unwrap();
        let end = s[start..].find("/usr/bin/printf").unwrap() + start;
        // Run the generated branch with a recording APT. Never execute a host install.
        let apt = "/usr/bin/env -i PATH=/usr/sbin:/usr/bin:/sbin:/bin HOME=/root DEBIAN_FRONTEND=noninteractive /usr/bin/apt-get";
        let branch = s[start..end]
            .replace(apt, "sim_apt")
            .replace(">> /var/log/creance-toolchain.log 2>&1", "")
            .replace("'\"$APT_OPTS\"'", "");
        assert!(!branch.contains("apt-get"));
        let program = format!(
            r#"
            downloads=0
            sim_apt() {{
                case " $* " in
                    *" --download-only "*) echo get
                        downloads=$((downloads+1))
                        test "$downloads" -gt "$FAILS" ;;
                    *" --no-download "*) echo install; test "$FAIL_INSTALL" = no ;;
                    *) echo unexpected; return 1 ;;
                esac
            }}
            {branch} echo build; then :; else echo failed; fi"#
        );
        for (failures, fail_install, expected) in [
            ("1", "no", "get\nget\ninstall\nbuild\n"),
            ("2", "no", "get\nget\nfailed\n"),
            ("0", "yes", "get\ninstall\nfailed\n"),
            ("0", "no", "get\ninstall\nbuild\n"),
        ] {
            let result = std::process::Command::new("sh")
                .args(["-c", &program])
                .env("FAILS", failures)
                .env("FAIL_INSTALL", fail_install)
                .output()
                .unwrap();
            assert!(result.status.success(), "{result:?}");
            assert_eq!(String::from_utf8(result.stdout).unwrap(), expected);
        }
    }

    #[test]
    fn display_bootstrap_is_bounded_and_uses_the_shared_builder() {
        for budget in [ToolchainBudget::LIMA, ToolchainBudget::QEMU] {
            let s = script_with(budget);
            // Linux MAX_ARG_STRLEN is 32 pages, including the NUL terminator.
            assert!(s.len() < 32 * 4096, "bootstrap is {} bytes", s.len());
            let start = s.find("timeout \"$TOOLCHAIN_BUDGET\" sh -c '").unwrap();
            let end = s.find("\n' || leg=cut\n").unwrap();
            let leg = &s[start..end];
            assert!(leg.contains("libxdamage-dev libxfixes-dev"));
            assert!(leg.contains("libavcodec-dev libavutil-dev"));
            assert!(leg.contains("/usr/bin/base64 -d | /usr/bin/env -i"));
            assert!(crate::toolchain::AUDIT.contains("/usr/local/bin/creance-display --check"));
            assert!(crate::toolchain::REQUIRED.contains(&"creance-display"));
        }
    }
}
