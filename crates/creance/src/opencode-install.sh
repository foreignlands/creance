# Official @opencode/cli platform tarballs. Pins are the SHA-512 values in
# dist.integrity for 2.6.7. Only the executable is extracted, after verification.
case "$(uname -m)" in
    x86_64|amd64)
        if grep -qiw avx2 /proc/cpuinfo; then
            target=linux-x64
            sha=e297e99b4aa662eac53d625edf47affe1c3a053b9bd2681d2e4060aae913b10c703a1fc3205d1eac9b01d2649b4fa5523094bc8bf6721e530e41502f49f6ef44
        else
            target=linux-x64-baseline
            sha=132c7d834131926d44ba408bf0558e4b00557ee3713941c1273fe1b098e2ce38fea010fceaeb577c9f1cb3db9c1a827ebe2a6965edd47ea1526904bafb7f5198
        fi ;;
    aarch64|arm64)
        target=linux-arm64
        sha=028ac74bf02360c39edbc248fc458156934b7fb79048ca54f2c19ff2b2bc484362c6d88a1ad6313d119dc0fbcd515b727fee6db95822c2698e8997624b82b552 ;;
    *) echo 'creance: OpenCode CLI 仅支持 Linux x64 和 arm64' >&2; exit 1 ;;
esac
url="https://registry.npmjs.org/@opencode/cli-$target/-/cli-$target-2.6.7.tgz"
dir="$HOME/.opencode/bin"
test ! -e "$dir/opencode" && test ! -L "$dir/opencode" ||
{ echo 'creance: 已有 OpenCode 入口，请检查后再安装' >&2; exit 1; }
mkdir -p "$HOME/.cache/creance"
f="$(mktemp "$HOME/.cache/creance/install.XXXXXXXX")"
trap 'rm -f -- "$f"' EXIT
reset=no
for attempt in 1 2 3 4 5; do
    if curl -q --noproxy '*' -fsSL --proto '=https' --proto-redir '=https' --max-filesize 268435456 --connect-timeout 30 -m 120 -o "$f" -C - "$url"; then
        break
    else
        rc=$?
    fi
    test "$attempt" -lt 5 || exit "$rc"
    case "$rc" in
        6|7|16|18|28|35|52|55|56|92) ;;
        33) test "$reset" = no || exit "$rc"; reset=yes; : > "$f" ;;
        *) exit "$rc" ;;
    esac
    sleep "$attempt"
done
printf '%s  %s\n' "$sha" "$f" | sha512sum -c - ||
{ echo 'creance: OpenCode 校验失败，已拒绝执行' >&2; exit 1; }
mkdir -p "$dir"
bin="$(mktemp "$dir/.creance-opencode.XXXXXXXX")"
trap 'rm -f -- "$f" "$bin"' EXIT
tar -xOzf "$f" package/bin/opencode > "$bin" && chmod 700 "$bin" &&
    timeout 30 "$bin" --version && ln -T "$bin" "$dir/opencode" ||
{ echo 'creance: OpenCode 解包、启动或发布失败，原有入口已保留' >&2; exit 1; }
