# Linux host or guest. The caller holds the per-user model lock and creates
# $root privately. Pin both size and digest from the official GitHub release
# asset metadata. The amd64 archive ships CPU and NVIDIA libraries together.
install_local_runtime() (
    set -o pipefail
    umask 077
    # Guest calls without arguments stay on their normal protected network.
    # Only a host install may supply a per-invocation loopback HTTP port.
    local -a network=(--noproxy '*')
    if (( $# )); then
        (( $# == 1 )) || exit 1
        if [[ $1 != direct ]]; then
            [[ $1 =~ ^[1-9][0-9]{0,4}$ ]] && (( $1 <= 65535 )) || exit 1
            network=(--proxy "http://127.0.0.1:$1" --noproxy '')
        fi
    fi
    local version=0.40.26 bytes=1757318934
    local sha=af4d3fd9162092b20626fcf1c28903d45fffe4b32a58a10343121467122a802d
    local url="https://github.com/ollama/ollama/releases/download/v$version/ollama-linux-amd64.tar.zst"
    local part="$root/.ollama-$version-amd64.tar.zst.part"
    local available size=0 attempt rc http reset=no digest stage
    [[ $(uname -m) == x86_64 ]] || { echo 'Ollama 自动安装仅支持 x86_64 来宾' >&2; exit 1; }
    [[ -d "$root" && ! -L "$root" && ! -e "$root/runtime" && ! -L "$root/runtime" ]] ||
        { echo 'Ollama 运行目录不可用，已保留原有文件' >&2; exit 1; }
    if [[ -e "$part" || -L "$part" ]]; then
        [[ ! -L "$part" && -f "$part" && -O "$part" && $(stat -c%h "$part") == 1 ]] ||
            { echo 'Ollama 下载缓存不可用' >&2; exit 1; }
        size=$(stat -c%s "$part") || exit 1
    fi
    # Keep space for the extracted runtime while retaining the download.
    available=$(df -B1 --output=avail "$root" | tail -1) || exit 1
    [[ $available =~ ^[[:space:]]*[0-9]+$ ]] && (( available >= 3221225472 + bytes - size )) ||
        { echo '来宾磁盘空间不足，请为安装 Ollama 预留约 5 GiB' >&2; exit 1; }
    for attempt in 1 2 3; do
        (( size < bytes )) || break
        if http=$(curl -q "${network[@]}" -fsL --proto '=https' --proto-redir '=https' \
            --connect-timeout 25 --speed-limit 1024 --speed-time 90 --max-time 9000 \
            --max-filesize "$bytes" -C - -o "$part" --write-out '%{http_code}' "$url"); then
            rc=0
        else
            rc=$?
        fi
        if [[ -f "$part" ]]; then size=$(stat -c%s "$part") || exit 1; fi
        (( size < bytes )) || break
        case "$rc" in
            0|6|7|16|18|28|35|52|55|56|92) ;;
            22) # Only retry transient HTTP errors, within the same resume budget.
                case "$http" in
                    408|429|500|502|503|504|522|524) ;;
                    *) break ;;
                esac ;;
            33) # Server rejected byte ranges. Restart at most once.
                [[ $reset == no ]] || break
                reset=yes
                rm -f -- "$part" || exit 1
                size=0 ;;
            *) break ;;
        esac
        if (( attempt < 3 )); then sleep "$attempt"; fi
    done
    (( size >= bytes )) || { echo 'Ollama 下载未完成，请检查网络后重试' >&2; exit 1; }
    digest=$(sha256sum < "$part") || exit 1
    if (( size != bytes )) || [[ ${digest%% *} != "$sha" ]]; then
        rm -f -- "$part"
        echo 'Ollama 安装包校验失败，请重新下载' >&2
        exit 1
    fi
    stage=$(mktemp -d "$root/.stage-XXXXXXXX") || exit 1
    trap 'rm -rf -- "$stage"' EXIT
    if command -v zstd >/dev/null; then
        zstd -dc -- "$part"
    else
        # Minimal Ubuntu images have libzstd but may omit the CLI. Stream
        # bounded blocks, as in zstd/examples/streaming_decompression.c.
        python3 -IB - "$part" <<'PY'
import ctypes as c, sys

class Buffer(c.Structure):
    _fields_ = [('data', c.c_void_p), ('size', c.c_size_t), ('pos', c.c_size_t)]

lib = c.CDLL('libzstd.so.1')
lib.ZSTD_createDCtx.restype = c.c_void_p
ctx = c.c_void_p(lib.ZSTD_createDCtx())
if not ctx:
    sys.exit(1)
lib.ZSTD_decompressStream.restype = c.c_size_t
lib.ZSTD_isError.argtypes = [c.c_size_t]
src = c.create_string_buffer(lib.ZSTD_DStreamInSize())
dst = c.create_string_buffer(lib.ZSTD_DStreamOutSize())
remaining = 1
with open(sys.argv[1], 'rb') as stream:
    while count := stream.readinto(src):
        data = Buffer(c.addressof(src), count, 0)
        while data.pos < data.size:
            out = Buffer(c.addressof(dst), len(dst), 0)
            remaining = lib.ZSTD_decompressStream(ctx, c.byref(out), c.byref(data))
            if lib.ZSTD_isError(remaining):
                sys.exit(1)
            sys.stdout.buffer.write(dst.raw[:out.pos])
lib.ZSTD_freeDCtx(ctx)
if remaining:
    sys.exit(1)
PY
    fi | tar --extract --ignore-zeros --no-same-owner --no-same-permissions -C "$stage" ||
        { echo 'Ollama 解压失败，请检查来宾空间或解压依赖后重试' >&2; exit 1; }
    [[ -f "$stage/bin/ollama" && -x "$stage/bin/ollama" && ! -L "$stage/bin/ollama" &&
       -f "$stage/lib/ollama/llama-server" && -x "$stage/lib/ollama/llama-server" ]] &&
        mv -nT -- "$stage" "$root/runtime" && [[ ! -d "$stage" ]] ||
        { echo 'Ollama 发布失败，已保留原有文件' >&2; exit 1; }
    trap - EXIT
    rm -f -- "$part"
)
