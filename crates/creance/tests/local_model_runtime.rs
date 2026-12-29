//! Offline contract for the Linux guest installer. Exercise the real shell,
//! archive reader and digest check in a fresh home with a local curl fixture.
#![cfg(target_os = "linux")]

use std::fs;
use std::process::Command;

#[test]
fn local_runtime_requires_verified_complete_bytes_and_never_replaces_a_directory() {
    let home = std::env::temp_dir().join(format!("runtime-{}", &creance_proxy::token()[..12]));
    fs::create_dir(&home).unwrap();
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/src/local-model-runtime.sh");
    let result = Command::new("bash")
        .env_clear()
        .env("HOME", &home)
        .env("PATH", "/usr/bin:/bin")
        .current_dir(&home)
        .args(["-c", CONTRACT, "fixture", script])
        .output()
        .unwrap();
    fs::remove_dir_all(home).unwrap();
    assert!(result.status.success(), "{result:?}");
    assert!(result.stdout.is_empty(), "{result:?}");
}

const CONTRACT: &str = r#"
set -euo pipefail
umask 077
mkdir -p pkg/bin pkg/lib/ollama
printf '#!/bin/sh\nexit 0\n' >pkg/bin/ollama
chmod +x pkg/bin/ollama
cp pkg/bin/ollama pkg/lib/ollama/llama-server
head -c 524288 /dev/urandom >pkg/lib/ollama/lib.so
tar -cf payload.tar -C pkg bin lib
python3 -IB - <<'PY'
import ctypes as c, pathlib
z = c.CDLL("libzstd.so.1")
data = pathlib.Path("payload.tar").read_bytes()
out = c.create_string_buffer(z.ZSTD_compressBound(len(data)))
n = z.ZSTD_compress(out, len(out), data, len(data), 1)
assert not z.ZSTD_isError(n)
pathlib.Path("payload").write_bytes(out.raw[:n])
PY
digest=$(sha256sum payload | cut -d' ' -f1)
bytes=$(stat -c%s payload)
grep -Fq 'af4d3fd9162092b20626fcf1c28903d45fffe4b32a58a10343121467122a802d' "$1"
sed -E "s/[a-f0-9]{64}/$digest/g; s/1757318934/$bytes/g" "$1" > fixture.sh
source fixture.sh
uname() { echo x86_64; }
sleep() { :; }
df() { if [[ $mode == full ]]; then echo 10; else echo 9000000000; fi; }
tar() {
    if [[ $mode == extract ]]; then return 2; fi
    /usr/bin/tar "$@" || return 2
    if [[ $mode == incomplete ]]; then chmod -x "$root"/.stage-*/lib/ollama/llama-server; fi
}
command() {
    if [[ $mode == lib && "$*" == '-v zstd' ]]; then return 1; fi
    builtin command "$@"
}
curl() {
    local out= resume= url= report=
    [[ $1 == -q ]] || return 2
    if [[ $mode == proxy_* ]]; then
        [[ $2 == --proxy && $3 == http://127.0.0.1:7897 && $4 == --noproxy && $5 == "" ]] || return 2
    else
        [[ $2 == --noproxy && $3 == "*" && " $* " != *" --proxy "* ]] || return 2
    fi
    [[ " $* " == *" --speed-limit 1024 --speed-time 90 "* && " $* " != *" --max-time 240 "* ]] || return 2
    while (( $# )); do
        case "$1" in
            -o|--output) shift; out=$1 ;;
            -C|--continue-at) shift; resume=$1 ;;
            -w|--write-out) shift; report=$1 ;;
            https://*) url=$1 ;;
        esac
        shift
    done
    [[ $resume == - && $url == https://github.com/ollama/ollama/releases/download/v0.40.26/ollama-linux-amd64.tar.zst ]] || return 2
    printf x >>count
    case "$mode" in
        cert) return 60 ;;
        forbidden) [[ $report == '%{http_code}' ]] && printf 403; return 22 ;;
        transient)
            [[ $(stat -c%s "$out") == 17 && $report == '%{http_code}' ]] || return 2
            case $(cat count) in
                x) printf 429; return 22 ;;
                xx) printf 503; return 22 ;;
            esac ;;
        tampered) head -c "$bytes" /dev/zero >"$out"; return 0 ;;
        race) mkdir "$root/runtime"; echo protected >"$root/runtime/keep" ;;
        range) if [[ -s $out ]]; then return 33; fi ;;
        slow|proxy_slow) head -c 17 payload >"$out"; return 18 ;;
        retry) [[ $(stat -c%s "$out") == 17 ]] || return 2 ;;
    esac
    local offset=0
    if [[ -s $out ]]; then offset=$(stat -c%s "$out"); fi
    tail -c +$((offset + 1)) payload >>"$out"
}
run() {
    mode=$1
    : >count
    if install_local_runtime "${@:4}"; then ok=yes; else ok=no; fi
    [[ $ok == "$2" && $(cat count) == "$3" ]] || { echo "failed $mode ($ok)" >&2; exit 1; }
    if [[ $ok == yes ]]; then
        [[ -x "$root/runtime/bin/ollama" ]]
        cmp "$root/runtime/lib/ollama/lib.so" pkg/lib/ollama/lib.so
    else
        [[ ! -e $root/runtime/bin/ollama ]]
    fi
}
root="$HOME/model runtime"
mkdir "$root"
run full no ''
run cert no x
run tampered no x
run slow no xxx
run retry yes x
root=$HOME/host
mkdir "$root"
run bad_route no '' http://example.org
run bad_port no '' 65536
run proxy_slow no xxx 7897
run proxy_retry yes x 7897
root=$HOME/direct
mkdir "$root"
run host_direct yes x direct
root=$HOME/blocked
mkdir "$root"
echo protected >private
ln -s "$HOME/private" "$root/.ollama-0.40.26-amd64.tar.zst.part"
run symlink no ''
[[ $(cat private) == protected ]]
root=$HOME/failed
mkdir "$root"
run extract no x
if compgen -G "$root/.stage-*" >/dev/null; then exit 1; fi
run incomplete no ''
run cached yes ''
root=$HOME/limited
mkdir "$root"
run slow no xxx
run range yes xx
root=$HOME/no-zstd
mkdir "$root"
run lib yes x
root=$HOME/occupied
mkdir "$root"
run race no x
run existing no ''
[[ $(cat "$root/runtime/keep") == protected ]]
root=$HOME/.local/share/creance/models
mkdir -p "$root"
run slow no xxx
run forbidden no x
run transient yes xxx
python3 -IB - "$(dirname "$1")/../tests/local_models.py" "$root" <<'PY'
import pathlib, runpy, sys
contract = runpy.run_path(sys.argv[1])["ColdInstall"]
contract().exercise_restart(pathlib.Path(sys.argv[2]))
PY
"#;
