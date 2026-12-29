#!/bin/sh
# Explicit offline import for a Linux profile. Never resolve a default profile.
set -eu
umask 077
fail() { printf '%s\n' "$1" >&2; exit 1; }
case "${CREANCE_CONFIG:-}" in
    /*/config.json) profile=${CREANCE_CONFIG%/config.json} ;;
    *) fail '请用 CREANCE_CONFIG 指定已初始化的配置文件绝对路径。' ;;
esac
test "$#" = 1 && test -f "$1" && test ! -L "$1" || fail '请指定一个普通归档文件。'
test -f "$CREANCE_CONFIG" && test ! -L "$CREANCE_CONFIG" || fail '配置文件不存在或是符号链接。'
test "$(stat -c %s -- "$1")" -le 268435456 || fail '组件超过 256 MiB。'
for dir in "$profile" "$profile/state" "$profile/state/images"; do
    if [ ! -e "$dir" ]; then mkdir -- "$dir"; fi
    test -d "$dir" && test ! -L "$dir" && test "$(stat -c %u -- "$dir")" = "$(id -u)" || fail '请使用自己的配置目录，禁止符号链接。'
done
tmp=$(mktemp "$dir/.import-XXXXXXXX")
trap 'rm -f -- "$tmp"' EXIT
head -c 268435456 -- "$1" >"$tmp"
pin=$(sha256sum <"$tmp")
pin=${pin%% *}
case "$pin" in
    9d942932535988091034dc94cc5f42b6dc8784d6366df3a36c4c9ccb3996f0c2) name=Node ;;
    59e3b43f8b3aaa292238fbdcfb36a93127debd53e212510dcdc2cc8812b4b57e) name=Chrome ;;
    223fab877e5795ce780ba39902e5f0b1113c1256ae244a7160f1165e017e9ccc) name=Mihomo ;;
    *) fail '归档与当前 Linux x86_64 固定版本的 SHA-256 不符。' ;;
esac
# Hard linking within the same directory publishes atomically without replacement.
if ! ln -T -- "$tmp" "$dir/$pin" 2>/dev/null; then
    test -f "$dir/$pin" && test ! -L "$dir/$pin" && cmp -s "$tmp" "$dir/$pin" || fail '不能安全写入缓存，已保留原文件。'
fi
printf '%s 已校验，可用于新建来宾。\n' "$name"
