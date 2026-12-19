#!/bin/sh
# Test the actual packaging entry point without installing or starting Codex.
set -eu
root=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd)
pack="$root/scripts/package-fleet-codex.sh"
case "$(uname -m)" in
    x86_64) target=x86_64-unknown-linux-musl; other=aarch64-unknown-linux-musl ;;
    aarch64) target=aarch64-unknown-linux-musl; other=x86_64-unknown-linux-musl ;;
    *) printf 'unsupported test host\n' >&2; exit 1 ;;
esac

tmp=$(mktemp -d)
trap 'rm -rf -- "$tmp"' EXIT
bin="$tmp/binaries with spaces"
mkdir "$bin" "$tmp/unpacked"
# ELF fixture only: there is no libc call, Rust build, or model invocation.
printf 'void _start(void) { for (;;) {} }\n' > "$tmp/static.c"
printf 'int main(void) { return 0; }\n' > "$tmp/dynamic.c"
cc -nostdlib -static "$tmp/static.c" -o "$bin/codex"
cc "$tmp/dynamic.c" -o "$tmp/dynamic"
cc -nostdlib -static-pie "$tmp/static.c" -o "$bin/codex-code-mode-host"
cp "$bin/codex" "$bin/codex-exec-server"
cp "$bin/codex" "$bin/bwrap"
cp "$bin/codex" "$bin/rg"
hash=$(sha256sum < "$bin/bwrap")
CODEX_BWRAP_SHA256=${hash%% *}
export CODEX_BWRAP_SHA256
# These sentinels fail if optional external build/download is requested.
mkdir "$tmp/shims"
for tool in cargo bazel curl dotslash; do
    printf '#!/bin/sh\necho invoked >> "%s"\nexit 99\n' "$tmp/external-call" > "$tmp/shims/$tool"
    chmod +x "$tmp/shims/$tool"
done
PATH="$tmp/shims:$PATH"
export PATH

"$pack" "$target" "$bin" "$bin/rg" "$tmp/first"
touch -m -t 200001010101 "$bin/"*
(umask 077; "$pack" "$target" "$bin" "$bin/rg" "$tmp/second")
archive="codex-package-$target.tar.gz"
cmp "$tmp/first/$archive" "$tmp/second/$archive"
cmp "$tmp/first/codex-package_SHA256SUMS" "$tmp/second/codex-package_SHA256SUMS"
(cd "$tmp/first" && sha256sum -c codex-package_SHA256SUMS)
tar -xzf "$tmp/first/$archive" -C "$tmp/unpacked"

for name in codex codex-code-mode-host codex-exec-server; do
    test -x "$tmp/unpacked/bin/$name"
    cmp "$bin/$name" "$tmp/unpacked/bin/$name"
done
test -x "$tmp/unpacked/codex-resources/bwrap"
test -x "$tmp/unpacked/codex-path/rg"
cmp "$bin/bwrap" "$tmp/unpacked/codex-resources/bwrap"
cmp "$bin/rg" "$tmp/unpacked/codex-path/rg"
test "$(stat -c %a "$tmp/unpacked/codex-package.json")" = 644
python3 - "$tmp/unpacked/codex-package.json" "$target" <<'PY'
import json
from pathlib import Path
import sys
meta = json.loads(Path(sys.argv[1]).read_text())
assert meta.pop("version")
assert meta == {
    "layoutVersion": 1, "target": sys.argv[2], "variant": "codex",
    "entrypoint": "bin/codex", "execServer": "bin/codex-exec-server",
    "resourcesDir": "codex-resources", "pathDir": "codex-path",
}, meta
PY

reject() {
    expected=$1
    shift
    if "$@" > "$tmp/stdout" 2> "$tmp/stderr"; then
        printf 'unexpected successful package: %s\n' "$*" >&2
        exit 1
    fi
    grep -F "$expected" "$tmp/stderr" > /dev/null
}
reject 'unsupported target' "$pack" x86_64-pc-windows-msvc "$bin" "$bin/rg" "$tmp/rejected"
reject 'unsupported target' "$pack" x86_64-apple-darwin "$bin" "$bin/rg" "$tmp/rejected"
reject 'unsupported target' "$pack" x86_64-unknown-linux-gnu "$bin" "$bin/rg" "$tmp/rejected"
reject 'wrong architecture' "$pack" "$other" "$bin" "$bin/rg" "$tmp/rejected"
reject 'is not a static executable' "$pack" "$target" "$bin" "$tmp/dynamic" "$tmp/rejected"
reject 'missing executable' "$pack" "$target" "$bin" "$bin/no-rg" "$tmp/rejected"
chmod -x "$bin/rg"
reject 'missing executable' "$pack" "$target" "$bin" "$bin/rg" "$tmp/rejected"
chmod +x "$bin/rg"
reject 'does not match CODEX_BWRAP_SHA256' env CODEX_BWRAP_SHA256= "$pack" "$target" "$bin" "$bin/rg" "$tmp/rejected"
reject 'does not match CODEX_BWRAP_SHA256' env CODEX_BWRAP_SHA256=wrong "$pack" "$target" "$bin" "$bin/rg" "$tmp/rejected"
test ! -e "$tmp/rejected"
reject 'cannot create new output directory' "$pack" "$target" "$bin" "$bin/rg" "$tmp/first"
cmp "$tmp/first/$archive" "$tmp/second/$archive"
printf '#!/bin/sh\necho "fixture tar failure" >&2\nexit 7\n' > "$tmp/shims/tar"
chmod +x "$tmp/shims/tar"
reject 'fixture tar failure' "$pack" "$target" "$bin" "$bin/rg" "$tmp/rejected"
test ! -e "$tmp/rejected"
test ! -e "$tmp/external-call"
build="$root/scripts/build-fleet-codex.sh"
for override in CODEX_SKIP_BWRAP_BUILD CODEX_BWRAP_SOURCE_DIR; do
    reject 'requires the checked-in bubblewrap sources without build overrides' \
        env "$override=" "$build" "$target" "$tmp" "$tmp/rejected"
    test ! -e "$tmp/rejected"
done
mkdir -m 0755 "$tmp/public-forge"
mkdir -m 0700 "$tmp/private-forge"
ln -s "$tmp/private-forge" "$tmp/symlink-forge"
for store in "$tmp/public-forge" "$tmp/symlink-forge" "$tmp/missing-forge"; do
    reject 'Forge store must be an existing owner-only directory' \
        env FLEET_FORGE_STORE="$store" "$build" "$target" "$tmp" "$tmp/rejected"
done
reject 'a Forge store cannot be used for the LLVM reference' \
    env FLEET_FORGE_STORE="$tmp/private-forge" "$build" --llvm-reference "$target" "$tmp" "$tmp/rejected"
test ! -e "$tmp/rejected"
printf 'fleet package: verified archive, reproducibility, 11 package negatives, and 6 release guard rejections\n'
