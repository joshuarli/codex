#!/bin/sh
# Bootstrap the canonical package from locally staged, prebuilt inputs.
set -eu
LC_ALL=C
export LC_ALL

usage() {
    printf '%s\n' 'Usage: package-fleet-codex.sh TARGET BIN_DIR RG_BIN NEW_OUTPUT_DIR' \
        'Targets: x86_64-unknown-linux-musl, aarch64-unknown-linux-musl, aarch64-apple-darwin' \
        "Linux: supply the build receipt's CODEX_BWRAP_SHA256 for the finalized bwrap."
}

die() {
    printf 'fleet package: %s\n' "$*" >&2
    exit 1
}

if [ "$#" -eq 1 ] && [ "$1" = "--help" ]; then
    usage
    exit 0
fi
if [ "$#" -ne 4 ]; then
    usage >&2
    exit 2
fi

target=$1
bin_dir=$2
rg_bin=$3
output=$4
# Keep file arguments from ever being parsed as options by target tools.
case "$bin_dir" in /*) ;; *) bin_dir="$PWD/$bin_dir" ;; esac
case "$rg_bin" in /*) ;; *) rg_bin="$PWD/$rg_bin" ;; esac
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)

case "$target" in
    x86_64-unknown-linux-musl) machine='Advanced Micro Devices X86-64' ;;
    aarch64-unknown-linux-musl) machine=AArch64 ;;
    aarch64-apple-darwin) machine= ;;
    *) die "unsupported target: $target" ;;
esac

check_executable() {
    binary=$1
    [ -f "$binary" ] && [ -x "$binary" ] || die "missing executable: $binary"

    if [ -n "$machine" ]; then
        elf=$(readelf -hW -lW -dW -- "$binary") || die "invalid ELF: $binary"
        actual_machine=$(printf '%s\n' "$elf" | awk -F ': *' '/Machine:/ {print $2}')
        [ "$actual_machine" = "$machine" ] || die "wrong architecture: $binary"
        if printf '%s\n' "$elf" | grep -Eq '^[[:space:]]*INTERP[[:space:]]|\((NEEDED|SONAME)\)'; then
            die "Linux artifact is not a static executable: $binary"
        fi
        if ! printf '%s\n' "$elf" | grep -Eq '^[[:space:]]*Type:[[:space:]]+(EXEC|DYN)[[:space:]]'; then
            die "wrong ELF file type: $binary"
        fi
    else
        architectures=$(lipo -archs "$binary") || die "invalid Mach-O: $binary"
        [ "$architectures" = arm64 ] || die "expected Apple Silicon only: $binary"
    fi
}

for name in codex codex-code-mode-host codex-exec-server; do
    check_executable "$bin_dir/$name"
done
check_executable "$rg_bin"
set --
if [ -n "$machine" ]; then
    check_executable "$bin_dir/bwrap"
    expected_bwrap=${CODEX_BWRAP_SHA256:-}
    # GNU sha256sum escapes pathnames containing backslashes; hash stdin
    # instead so path text is not part of the intermediate value.
    digest=$(sha256sum < "$bin_dir/bwrap")
    [ "${digest%% *}" = "$expected_bwrap" ] || die 'bwrap does not match CODEX_BWRAP_SHA256 from the build receipt'
    set -- --bwrap-bin "$bin_dir/bwrap"
fi

# Claim one new directory; never overwrite an existing artifact or input.
mkdir -- "$output" || die "cannot create new output directory: $output"
work=
complete=false
cleanup() {
    if [ -n "$work" ]; then rm -rf -- "$work"; fi
    if [ "$complete" = false ]; then
        rm -f -- "$output/$archive" "$output/codex-package_SHA256SUMS"
        rmdir -- "$output" || :
    fi
}
archive="codex-package-$target.tar.gz"
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
work=$(mktemp -d "$output/.assembly.XXXXXXXX")
umask 022

# Provide every input explicitly: the existing layout validator stages exactly
# these bytes, and never invokes Cargo, Bazel, or the ripgrep downloader.
CODEX_REPO_ROOT="$root" python3 "$root/scripts/build_codex_package.py" \
    --target "$target" --package-dir "$work/package" --strip none \
    --entrypoint-bin "$bin_dir/codex" \
    --code-mode-host-bin "$bin_dir/codex-code-mode-host" \
    --exec-server-bin "$bin_dir/codex-exec-server" --rg-bin "$rg_bin" "$@"

for name in codex codex-code-mode-host codex-exec-server; do
    check_executable "$work/package/bin/$name"
done
check_executable "$work/package/codex-path/rg"
if [ -n "$machine" ]; then
    check_executable "$work/package/codex-resources/bwrap"
    digest=$(sha256sum < "$work/package/codex-resources/bwrap")
    [ "${digest%% *}" = "$expected_bwrap" ] || die 'packaged bwrap does not match the build receipt'
fi
# Require fleet GNU tar/gzip; stable package paths, modes, ownership and
# timestamps make archive bytes independent of input mtimes and stage paths.
tar --format=ustar --sort=name --owner=0 --group=0 --numeric-owner \
    --mode='u+rwX,go+rX,go-w' --mtime=@0 -cf "$work/package.tar" \
    -C "$work/package" -- bin codex-package.json codex-path codex-resources
gzip -n -c -- "$work/package.tar" > "$work/$archive"
(
    cd -- "$work"
    sha256sum -- "$archive" > codex-package_SHA256SUMS
)
mv -- "$work/$archive" "$work/codex-package_SHA256SUMS" "$output/"
complete=true
printf 'Built %s/%s\n' "$output" "$archive"
