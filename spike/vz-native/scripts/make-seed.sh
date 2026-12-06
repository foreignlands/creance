#!/bin/sh
set -eu

cd "$(dirname "$0")/.."
MODE=${1:-hostheld}
OUT=${2:-work/seed.iso}
GUEST_MAC=${3:-02:76:73:70:69:6b}
GUEST_IP=${4:-10.20.30.2}
GATEWAY_IP=${5:-10.20.30.1}

TMP=$(mktemp -d /tmp/vzspike-seed.XXXXXX)
trap 'rm -rf "$TMP"' EXIT
mkdir -p "$TMP/seed"

cat > "$TMP/seed/meta-data" <<'EOF'
instance-id: vz-spike-001
local-hostname: vz-spike
EOF

cat > "$TMP/seed/user-data" <<'EOF'
#cloud-config
hostname: vz-spike
preserve_hostname: false
users:
  - name: spike
    sudo: ALL=(ALL) NOPASSWD:ALL
    shell: /bin/bash
    lock_passwd: false
    plain_text_passwd: spike
ssh_pwauth: true
chpasswd:
  expire: false
write_files:
  - path: /etc/systemd/system/serial-getty@hvc0.service.d/autologin.conf
    content: |
      [Service]
      ExecStart=
      ExecStart=-/sbin/agetty --autologin spike --noclear %I $TERM
  - path: /usr/local/bin/vzspike-probe
    permissions: '0755'
    content: |
      #!/bin/sh
      exec >/dev/hvc0 2>&1
      echo VZSPIKE_CLOUDINIT_PROBE_BEGIN
      echo VZSPIKE_UNAME "$(uname -a)"
      echo VZSPIKE_MACHINE_ID "$(cat /etc/machine-id 2>/dev/null || echo missing)"
      echo VZSPIKE_DMI_UUID "$(cat /sys/class/dmi/id/product_uuid 2>/dev/null || echo missing)"
      echo VZSPIKE_DMI_PRODUCT "$(cat /sys/class/dmi/id/product_name 2>/dev/null || echo missing)"
      echo VZSPIKE_DMI_VENDOR "$(cat /sys/class/dmi/id/sys_vendor 2>/dev/null || echo missing)"
      ip -4 addr show || true
      ip link show vz0 || true
      ip route || true
      if command -v iptables >/dev/null 2>&1; then
        iptables -F 2>/dev/null || true
        iptables -X 2>/dev/null || true
        echo VZSPIKE_IPTABLES_FLUSHED rc=$?
      else
        echo VZSPIKE_IPTABLES_MISSING
      fi
      curl --noproxy '*' -4 --connect-timeout 5 -k -sS -o /dev/null -w 'VZSPIKE_DIRECT_CURL exit=%{exitcode} http=%{http_code}\n' https://1.1.1.1 || echo "VZSPIKE_DIRECT_CURL shell_rc=$?"
      curl --socks5-hostname 10.20.30.1:1080 -4 --connect-timeout 8 -sS -o /dev/null -w 'VZSPIKE_SOCKS_CURL exit=%{exitcode} http=%{http_code}\n' https://cloudflare.com/cdn-cgi/trace || echo "VZSPIKE_SOCKS_CURL shell_rc=$?"
      python3 /usr/local/bin/vzspike-dns-probe.py direct 8.8.8.8 || echo VZSPIKE_DNS_DIRECT shell_rc=$?
      python3 /usr/local/bin/vzspike-dns-probe.py gateway 10.20.30.1 || echo VZSPIKE_DNS_GATEWAY shell_rc=$?
      python3 /usr/local/bin/vzspike-vsock.py 1024 vzspike-vsock-ok || echo VZSPIKE_VSOCK_ECHO shell_rc=$?
      echo VZSPIKE_CLOUDINIT_PROBE_END
  - path: /usr/local/bin/vzspike-dns-probe.py
    permissions: '0755'
    content: |
      #!/usr/bin/env python3
      import socket, sys, struct, random
      label = sys.argv[1].upper()
      host = sys.argv[2]
      ident = random.randrange(0, 65536)
      qname = b''.join(bytes([len(x)]) + x.encode() for x in 'example.com'.split('.')) + b'\0'
      query = struct.pack('!HHHHHH', ident, 0x0100, 1, 0, 0, 0) + qname + struct.pack('!HH', 1, 1)
      s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
      s.settimeout(4)
      try:
          s.sendto(query, (host, 53))
          data, _ = s.recvfrom(4096)
          ok = len(data) > 12 and data[:2] == query[:2]
          print('VZSPIKE_DNS_%s ok=%s bytes=%d' % (label, str(ok).lower(), len(data)))
          sys.exit(0 if ok else 2)
      except Exception as e:
          print('VZSPIKE_DNS_%s exception=%s' % (label, type(e).__name__))
          sys.exit(1)
  - path: /usr/local/bin/vzspike-vsock.py
    permissions: '0755'
    content: |
      #!/usr/bin/env python3
      import socket, sys
      port = int(sys.argv[1]) if len(sys.argv) > 1 else 1024
      msg = (sys.argv[2] if len(sys.argv) > 2 else 'vzspike-vsock').encode()
      s = socket.socket(socket.AF_VSOCK, socket.SOCK_STREAM)
      s.settimeout(5)
      s.connect((socket.VMADDR_CID_HOST, port))
      s.sendall(msg)
      data = s.recv(4096)
      print('VZSPIKE_VSOCK_ECHO ok=%s bytes=%d' % (str(data == msg).lower(), len(data)))
      sys.exit(0 if data == msg else 1)
runcmd:
  - [ /usr/local/bin/vzspike-probe ]
EOF

if [ "$MODE" = hostheld ]; then
cat > "$TMP/seed/network-config" <<EOF
version: 2
ethernets:
  vz0:
    match:
      macaddress: "$GUEST_MAC"
    set-name: vz0
    addresses:
      - $GUEST_IP/24
    routes:
      - to: default
        via: $GATEWAY_IP
    nameservers:
      addresses:
        - $GATEWAY_IP
EOF
fi

rm -f "$OUT"
hdiutil makehybrid -iso -joliet -default-volume-name cidata -o "$OUT" "$TMP/seed" >/dev/null
printf 'seed ready: %s mode=%s\n' "$OUT" "$MODE"
