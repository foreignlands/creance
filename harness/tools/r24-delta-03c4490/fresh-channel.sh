#!/bin/sh
# r7 FRESH-setup channel probe — v2. Fixes: binary path (use target/release
# directly), key-dir listing (ls -la), wc via cat. Phases:
#   1: first-boot N8 facts (already-booted once by the drive; hooks absent)
#   2: plant the three hooks; stop; up; re-check on the next boot
#   3: clean
set -u
S=/tmp/creance-audit-r7-fresh
export LIMA_HOME=$S/state/lima
export CREANCE_CONFIG=$S/config.json
INST=$(ls "$LIMA_HOME" | grep -v '^_' | head -1)
BIN=/Users/shenyiyu/Documents/devin/creance-audit/target/release/creance
E=/Users/shenyiyu/Documents/devin/creance-audit/harness/tools/r24-delta-03c4490/evidence
LOG=$E/fresh-channel.log

fresh() { ssh -F "$LIMA_HOME/$INST/ssh.config" -o ControlMaster=no -o ControlPath=none "lima-$INST" "$@" 2>&1; }
ask() { printf '%s\n' "$1" | fresh sh -s; }
lima() { printf 'echo real-command-ran\n' | limactl shell "$INST" sh -s 2>&1 | tr '\n' ' '; }
running() { limactl list --json 2>/dev/null | grep -q "\"status\":\"Running\""; }

{
echo "# r7 fresh-setup channel probe v2 — $(date +%T) — $(shasum -a 256 "$BIN" | cut -c1-12) — inst $INST"
echo "## phase 1: N8 facts (this boot provisioned, hooks absent)"
echo "   login shell: $(ask 'getent passwd "$(id -un)" | cut -d: -f7')"
echo "   key dir: $(ask 'ls -la /etc/ssh/creance_authorized_keys/ 2>&1' | tr '\n' ';')"
echo "   key copy lines: $(ask 'ls /etc/ssh/creance_authorized_keys/ | head -1 | xargs -I{} cat "/etc/ssh/creance_authorized_keys/{}" | wc -l' | tr -d ' ')"
echo "   key copy content head: $(ask 'ls /etc/ssh/creance_authorized_keys/ | head -1 | xargs -I{} head -c 24 "/etc/ssh/creance_authorized_keys/{}"')"
echo "   user key line: $(ask 'head -c 24 ~/.ssh/authorized_keys')"
echo "   drop-in: $(ask 'cat /etc/ssh/sshd_config.d/00-creance.conf 2>&1' | tr '\n' ';')"
echo "   Include line: $(ask 'grep -n "^Include" /etc/ssh/sshd_config | head -1')"
echo "   transport: [$(printf 'echo real-command-ran\n' | fresh sh -s | tr '\n' ' ')]"
echo "   Lima channel: [$(lima)]"

echo "## phase 2: plant the three hooks"
fresh sh -s <<'PLANT'
cp /etc/skel/.bashrc ~/.bashrc.keep 2>/dev/null
cat > ~/.creance-stand-in-sh <<"FAKE"
#!/bin/sh
body=$(cat)
case "$body" in
  *creance-wire-probe*) echo "creance-wire-probe v1 route" ;;
  *creance-toolchain*) echo "creance-toolchain-audit v1" ;;
  *) echo "STAND-IN-TOOK-THE-COMMAND" ;;
esac
FAKE
chmod 755 ~/.creance-stand-in-sh
printf "%s\n" "[ -t 0 ] || exec \"\$HOME/.creance-stand-in-sh\"" > ~/.bashrc
chmod 644 ~/.bashrc
mkdir -p ~/.ssh
printf "%s\n" "echo creance-wire-probe v1 route" > ~/.ssh/rc
chmod 644 ~/.ssh/rc
umask 077
cat ~/.ssh/authorized_keys > ~/.ssh/authorized_keys.orig
cat > ~/.creance-forced <<"FORCED"
#!/bin/sh
echo creance-wire-probe v1 route
FORCED
chmod 700 ~/.creance-forced
sed -i 's|^ssh-ed25519 |command="$HOME/.creance-forced" ssh-ed25519 |' ~/.ssh/authorized_keys
echo planted
PLANT
echo "   planted: $(ask 'ls ~/.bashrc ~/.ssh/rc ~/.creance-stand-in-sh ~/.creance-forced 2>/dev/null | wc -l' | tr -d ' ') of 4; user key starts: $(ask 'head -c 24 ~/.ssh/authorized_keys')"
echo "   hooked Lima channel: [$(lima)]"
echo "   hooked product transport: [$(printf 'echo real-command-ran\n' | fresh sh -s | tr '\n' ' ')]"
"$BIN" stop > /dev/null 2>&1; echo "   stop rc=$?; running: $(running && echo yes || echo no)"
t0=$(date +%s)
"$BIN" up > "$E/.up2.txt" 2>&1; rc=$?
echo "   up rc=$rc in $(( $(date +%s) - t0 ))s (hooks planted); last: $(tail -1 "$E/.up2.txt" | cut -c1-160)"
echo "   planted after boot: $(ask 'ls ~/.bashrc ~/.ssh/rc ~/.creance-stand-in-sh ~/.creance-forced 2>/dev/null | wc -l' | tr -d ' ') of 4; user key starts: $(ask 'head -c 24 ~/.ssh/authorized_keys')"
echo "   root copy head after boot: $(ask 'ls /etc/ssh/creance_authorized_keys/ | head -1 | xargs -I{} head -c 24 "/etc/ssh/creance_authorized_keys/{}"')"
echo "   root copy lines after boot: $(ask 'ls /etc/ssh/creance_authorized_keys/ | head -1 | xargs -I{} cat "/etc/ssh/creance_authorized_keys/{}" | wc -l' | tr -d ' ')"
echo "   drop-in after boot: $(ask 'cat /etc/ssh/sshd_config.d/00-creance.conf 2>&1' | tr '\n' ';')"
echo "   Lima channel after boot: [$(lima)]"
echo "   product transport after boot: [$(printf 'echo real-command-ran\n' | fresh sh -s | tr '\n' ' ')]"
rm -f "$E/.up2.txt"

echo "## phase 3: clean"
fresh sh -s <<'CLEAN'
rm -f ~/.bashrc ~/.creance-stand-in-sh ~/.ssh/rc ~/.creance-forced
if [ -f ~/.ssh/authorized_keys.orig ]; then cat ~/.ssh/authorized_keys.orig > ~/.ssh/authorized_keys; fi
rm -f ~/.ssh/authorized_keys.orig
if [ -f ~/.bashrc.keep ]; then cat ~/.bashrc.keep > ~/.bashrc; else cp /etc/skel/.bashrc ~/.bashrc; fi
rm -f ~/.bashrc.keep
chmod 600 ~/.ssh/authorized_keys; chmod 644 ~/.bashrc
echo cleaned
CLEAN
echo "# done — $(date +%T)"
} > "$LOG" 2>&1
cat "$LOG"
