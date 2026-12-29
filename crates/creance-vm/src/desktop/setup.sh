# One-time setup on a fresh guest. The worker needs an active egress lock.
# No software repository is registered and no vendor code runs here.
set -eu
umask 022
dir=/usr/local/lib/creance-desktop
for file in "$dir" /var/lib/creance-desktops /etc/apparmor.d/creance-desktops \
            /etc/systemd/system/creance-desktop.socket /etc/systemd/system/creance-desktop@.service
do
    if [ -e "$file" ] || [ -L "$file" ]; then exit 1; fi
done
if getent passwd creance-desktop >/dev/null; then exit 1; fi
useradd --system --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin creance-desktop
mkdir "$dir"
cat > "$dir/installer.py" <<'INSTALLER'
@INSTALLER@
INSTALLER
cat > "$dir/trust.json" <<'TRUST'
@TRUST@
TRUST
# Only these two verified, service-owned executables need the browser
# namespace permission. Never grant it to a user-writable download path.
cat > /etc/apparmor.d/creance-desktops <<'DESKTOP_ARMOR'
abi <abi/4.0>,
include <tunables/global>
profile creance-claude /var/lib/creance-desktops/claude-desktop/usr/lib/claude-desktop/claude-desktop flags=(unconfined) {
  userns,
}
profile creance-chatgpt /var/lib/creance-desktops/chatgpt/usr/lib/chatgpt/ChatGPT flags=(unconfined) {
  userns,
}
DESKTOP_ARMOR
if [ "$(cat /proc/sys/kernel/apparmor_restrict_unprivileged_userns 2>/dev/null || true)" = 1 ]; then
    apparmor_parser -r /etc/apparmor.d/creance-desktops
fi
cat > /etc/systemd/system/creance-desktop.socket <<'SOCKET'
[Unit]
Description=Local native application requests

[Socket]
ListenStream=/run/creance-desktop.sock
SocketUser=@SESSION@
SocketMode=0600
Accept=yes
MaxConnections=2
Backlog=2

[Install]
WantedBy=sockets.target
SOCKET
cat > /etc/systemd/system/creance-desktop@.service <<'SERVICE'
[Unit]
Description=Install a verified native application
ConditionFileIsExecutable=/usr/local/lib/creance-desktop/request
Requisite=egress-lock.service
After=egress-lock.service

[Service]
User=creance-desktop
StateDirectory=creance-desktops
StateDirectoryMode=0755
StandardInput=socket
StandardOutput=null
StandardError=journal
ExecStart=/usr/bin/python3 -IB /usr/local/lib/creance-desktop/installer.py
Environment=PATH=/usr/bin:/bin LC_ALL=C.UTF-8
UMask=0022
RuntimeMaxSec=840
TimeoutStopSec=5
NoNewPrivileges=yes
ProtectSystem=strict
ProtectHome=yes
PrivateDevices=yes
PrivateTmp=yes
ProtectKernelTunables=yes
ProtectKernelModules=yes
ProtectControlGroups=yes
RestrictAddressFamilies=AF_UNIX AF_INET AF_INET6 AF_NETLINK
RestrictSUIDSGID=yes
CapabilityBoundingSet=
SERVICE
systemctl daemon-reload
systemctl enable --now creance-desktop.socket
# Publish the client last. A timeout or failure before this rename also
# keeps the socket worker inert, even if the unit was already enabled.
cat > "$dir/.request" <<'REQUEST'
@REQUEST@
REQUEST
chmod 755 "$dir/.request"
ln -s request "$dir/update-v1"
mv "$dir/.request" "$dir/request"
