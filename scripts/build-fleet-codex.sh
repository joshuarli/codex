#!/bin/sh
# Native Linux source-to-artifact bootstrap; no publication or host setup.
set -eu
LC_ALL=C
export LC_ALL

BUILDLIB_REV=251b059ba139c87f4e0b7c41ada8b852d32357c4
RUST_CHANNEL=nightly-2026-11-09
RUST_COMMIT=5b7b37aefcb5b2fba3c2392bc9065b9e4602d494

usage() {
    printf '%s\n' 'Usage: build-fleet-codex.sh [--llvm-reference] TARGET V8_INPUT_DIR NEW_OUTPUT_DIR' \
        'Targets: x86_64-unknown-linux-musl, aarch64-unknown-linux-musl; native builds only.' \
        'Required: BUILDLIB_ROOT, FLEET_RUST_BIN, CARGO_HOME, and verified native musl build inputs.' \
        'Uses pinned Forge by default, with a hard error on target Rust LLVM fallback.'
}

die() {
    printf 'fleet build: %s\n' "$*" >&2
    exit 1
}

sha() {
    sum=$(sha256sum < "$1") || return 1
    printf '%s\n' "${sum%% *}"
}

absolute() {
    case "$1" in /*) printf '%s\n' "$1" ;; *) printf '%s/%s\n' "$PWD" "$1" ;; esac
}

mode=forge-strict
case "${1:-}" in
    --help|-h) usage; exit 0 ;;
    --llvm-reference) mode=llvm-reference; shift ;;
esac
if [ "$#" -ne 3 ]; then usage >&2; exit 2; fi

target=$1
case "$target" in
    x86_64-unknown-linux-musl|aarch64-unknown-linux-musl) ;;
    *) die "unsupported Linux release target: $target" ;;
esac
[ "$(uname -s):$(uname -m)" = "Linux:${target%%-*}" ] || die "need a native $target build host"
if [ "${CODEX_SKIP_BWRAP_BUILD+x}${CODEX_BWRAP_SOURCE_DIR+x}" ]; then
    die 'fleet release requires the checked-in bubblewrap sources without build overrides'
fi

v8_dir=$(absolute "$2")
out=$(absolute "$3")
store_mode=isolated
private_store=
if [ -n "${FLEET_FORGE_STORE:-}" ]; then
    [ "$mode" = forge-strict ] || die 'a Forge store cannot be used for the LLVM reference'
    private_store=$(absolute "$FLEET_FORGE_STORE")
    [ -d "$private_store" ] && [ ! -L "$private_store" ] &&
        [ "$(stat -c '%u:%a' -- "$private_store")" = "$(id -u):700" ] ||
        die 'Forge store must be an existing owner-only directory (mode 0700)'
    store_mode=private-reuse
fi
parent=$(dirname -- "$out")
[ -d "$parent" ] || die "output parent is not a directory: $parent"
[ ! -e "$out" ] && [ ! -L "$out" ] || die "output already exists: $out"
root=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
sources=$(git -C "$root" rev-parse --verify HEAD) || die 'a Git checkout is required'
git_state=$(git -C "$root" status --porcelain --untracked-files=normal)
[ -z "$git_state" ] || die 'build from a clean source checkout'
bwrap_vendor=codex-rs/vendor/bubblewrap
bwrap_tree=$(git -C "$root" rev-parse --verify "$sources:$bwrap_vendor")
[ -z "$(git -C "$root" ls-files --others -- "$bwrap_vendor")" ] ||
    die 'untracked inputs in the checked-in bubblewrap source directory'

buildlib=$(absolute "${BUILDLIB_ROOT:?set BUILDLIB_ROOT to the pinned Buildlib checkout}")
rust=$(absolute "${FLEET_RUST_BIN:?set FLEET_RUST_BIN to the native pinned toolchain bin directory}")
CARGO_HOME=$(absolute "${CARGO_HOME:?set CARGO_HOME to the prepared locked source cache}")
export CARGO_HOME
[ "$(git -C "$buildlib" rev-parse --verify HEAD)" = "$BUILDLIB_REV" ] || die "need Buildlib $BUILDLIB_REV"
git_state=$(git -C "$buildlib" status --porcelain --untracked-files=normal)
[ -z "$git_state" ] || die 'need an unmodified Buildlib checkout'
[ -x "$rust/rustc" ] && [ -x "$rust/cargo" ] || die 'missing pinned rustc or Cargo'
compiler=$("$rust/rustc" -vV) || die "native musl rustc is not runnable"
printf '%s\n' "$compiler" | grep -Fxq "host: $target" || die "rustc host does not match $target"
printf '%s\n' "$compiler" | grep -Fxq "commit-hash: $RUST_COMMIT" || die "rustc does not match $RUST_CHANNEL"
"$rust/cargo" -vV | grep -Fxq "host: $target" || die "Cargo host does not match $target"

# Keep target flags independent of host proc macros and build scripts.
# Refuse ambient Cargo compiler/linker overrides instead of treating them as proof.
if env | grep -Eq '^(RUSTC_WRAPPER|RUSTC_WORKSPACE_WRAPPER|RUSTC_BOOTSTRAP|RUSTFLAGS|CARGO_ENCODED_RUSTFLAGS|CARGO_BUILD_RUSTC[^=]*|CARGO_BUILD_RUSTFLAGS|CARGO_TARGET_[^=]*_(LINKER|RUSTFLAGS)|(HOST_|TARGET_)?(CC|CXX|CFLAGS|CXXFLAGS|LDFLAGS)(_[^=]+)?|PKG_CONFIG(_PATH|_LIBDIR|_SYSROOT_DIR))=.+$'; then
    die 'remove ambient compiler, linker and pkg-config overrides before a fleet build'
fi
cc_path=$(command -v cc) || die 'a native musl C compiler is required'
cxx_path=$(command -v c++) || die 'a native musl C++ compiler is required'
for native_compiler in "$cc_path" "$cxx_path"; do
    case "$("$native_compiler" -dumpmachine)" in
        "${target%%-*}"*-linux-musl*) ;;
        *) die "compiler does not target $target: $native_compiler" ;;
    esac
done
RUSTFLAGS='-C target-feature=+crt-static'
CC=$cc_path CXX=$cxx_path RUSTC=$rust/rustc
export RUSTFLAGS CC CXX RUSTC
cfg=$("$RUSTC" --print cfg --target "$target" -C target-feature=+crt-static)
printf '%s\n' "$cfg" | grep -Fxq 'target_env="musl"' || die 'rustc target is not musl'
printf '%s\n' "$cfg" | grep -Fxq 'target_feature="crt-static"' || die 'rustc target does not use static CRT'

# Consume the same upstream V8 manifest root as ordinary Codex CI. Rusty V8 and
# the native runtime are not Forge output. No V8 or Cargo fetch is done here.
v8_version=$(CODEX_REPO_ROOT="$root" python3 "$root/.github/scripts/rusty_v8_bazel.py" resolved-v8-crate-version)
v8_manifest="rusty_v8_ptrcomp_sandbox_release_$target.sha256"
v8_archive="librusty_v8_ptrcomp_sandbox_release_$target.a.gz"
v8_bindings="src_binding_ptrcomp_sandbox_release_$target.rs"
v8_trust="$root/third_party/v8/rusty_v8_$(printf '%s' "$v8_version" | tr . _)_release_manifests.sha256"
check_pin() {
    file_sha=$(sha "$1/$2") || die "missing $2"
    [ -f "$3" ] || die "missing input manifest: $3"
    expected=$(awk -v file="$2" '$2 == file {print $1}' "$3")
    [ "$file_sha" = "$expected" ] || die "checksum mismatch or no unique pin for $2"
}
check_pin "$v8_dir" "$v8_manifest" "$v8_trust"
check_pin "$v8_dir" "$v8_archive" "$v8_dir/$v8_manifest"
check_pin "$v8_dir" "$v8_bindings" "$v8_dir/$v8_manifest"
RUSTY_V8_ARCHIVE=$v8_dir/$v8_archive
RUSTY_V8_SRC_BINDING_PATH=$v8_dir/$v8_bindings
export RUSTY_V8_ARCHIVE RUSTY_V8_SRC_BINDING_PATH
unset V8_FROM_SOURCE RUSTY_V8_MIRROR CODEX_BWRAP_SHA256

# Use the maintained Buildlib XSH installer and immutable tool pins. A private
# run cache keeps the receipt separate from untrusted or previously warmed stores.
work=$(mktemp -d)
handoff=
claimed=false
cleanup() {
    rm -rf -- "$work"
    if [ -n "$handoff" ]; then rm -rf -- "$handoff"; fi
    if [ "$claimed" = true ]; then rmdir -- "$out" || :; fi
}
trap cleanup EXIT
trap 'exit 1' HUP INT TERM
CARGO_TARGET_DIR=$work/target
FORGE_HOME=$work/forge
FORGE_STORE=${private_store:-$work/forge-store}
FORGE_OFFLINE=1
FORGE_CARGO=$rust/cargo
FORGE_RUSTC=$rust/rustc
FORGE_VERBOSE=1
STABLE_GIT_COMMIT=$sources
RUNNER_TEMP=$work
export CARGO_TARGET_DIR FORGE_HOME FORGE_STORE FORGE_OFFLINE FORGE_CARGO FORGE_RUSTC
export FORGE_VERBOSE STABLE_GIT_COMMIT RUNNER_TEMP
lock=$root/.github/tools.lock.json
set -- rg
if [ "$mode" = forge-strict ]; then set -- forge "$@"; fi
if [ -n "${FLEET_TOOL_ARCHIVES:-}" ]; then
    asset_dir=$(absolute "$FLEET_TOOL_ARCHIVES")
    xsh=$(absolute "${FLEET_XSH_BIN:?provide the Buildlib-pinned XSH binary for staged archives}")
    runtime_lock=$buildlib/bootstrap/xsh-runtime.lock
    runtime_sha=$(awk -v triple="$target" '$1 == triple {print $4}' "$runtime_lock")
    runtime_size=$(awk -v triple="$target" '$1 == triple {print $3}' "$runtime_lock")
    [ -f "$xsh" ] && [ -x "$xsh" ] && [ "$(wc -c < "$xsh")" -eq "$runtime_size" ] &&
        [ "$(sha "$xsh")" = "$runtime_sha" ] || die 'XSH runtime does not match the Buildlib pin'
    XSH_MODULE_PATH=$buildlib/src/buildlib/xsh
    export XSH_MODULE_PATH
    # Only transport differs: Buildlib still checks archive size, digest and
    # extraction invariants, then publishes the same content-addressed payload.
    "$xsh" "$root/scripts/fleet-offline-tool-inputs.xsh" -- "$asset_dir" \
        tools install "$@" --lock "$lock" --cache "$work/tools" > "$work/tool-paths"
else
    BUILDLIB_EXECUTOR=xsh "$buildlib/setup/run" \
        tools install "$@" --lock "$lock" --cache "$work/tools" > "$work/tool-paths"
fi
while IFS= read -r path; do
    case "$path" in "$work/tools/"*) PATH=$path:$PATH ;; *) die 'Buildlib returned a path outside the private tool cache' ;; esac
done < "$work/tool-paths"
export PATH
if [ -n "${FLEET_TOOL_ARCHIVES:-}" ]; then
    "$xsh" "$XSH_MODULE_PATH/install.xsh" -- \
        tools receipt "$@" --lock "$lock" --cache "$work/tools" --receipt "$work/tools.json"
else
    BUILDLIB_EXECUTOR=xsh "$buildlib/setup/run" \
        tools receipt "$@" --lock "$lock" --cache "$work/tools" --receipt "$work/tools.json"
fi
rg_bin=$(command -v rg)
case "$rg_bin" in "$work/tools/"*) ;; *) die 'ripgrep was not selected from the locked tool cache' ;; esac

forge_hash=
backend_hash=
if [ "$mode" = forge-strict ]; then
    forge=$(command -v forge)
    case "$forge" in "$work/tools/"*) ;; *) die 'Forge was not selected from the locked tool cache' ;; esac
    FORGE_BACKEND=$(dirname -- "$forge")/../lib/librustc_codegen_forge.so
    [ -f "$FORGE_BACKEND" ] || die 'missing matching Forge backend from Buildlib'
    export FORGE_BACKEND
    forge_hash=$(sha "$forge")
    backend_hash=$(sha "$FORGE_BACKEND")
fi

compile() {
    if [ "$mode" = forge-strict ]; then
        "$forge" build --no-llvm-fallback --offline --locked --release --target "$target" "$@"
    else
        "$rust/cargo" build --offline --locked --release --target "$target" "$@"
    fi
}
cd "$root/codex-rs"
CODEX_REQUIRE_VENDORED_BWRAP=1
export CODEX_REQUIRE_VENDORED_BWRAP
compile --bin bwrap
binary_dir=$CARGO_TARGET_DIR/$target/release
strip --strip-debug --strip-unneeded "$binary_dir/bwrap"
bwrap_version=$("$binary_dir/bwrap" --version) || die 'built bubblewrap did not report its version'
[ "$bwrap_version" = 'bubblewrap built for Codex' ] || die 'unexpected bundled bubblewrap identity'
CODEX_BWRAP_SHA256=$(sha "$binary_dir/bwrap")
export CODEX_BWRAP_SHA256
compile --bin codex --bin codex-code-mode-host --bin codex-exec-server

# Archive-only assemblies are not release evidence. Generate provenance only
# after all source binaries linked and passed the existing artifact checks.
"$root/scripts/package-fleet-codex.sh" "$target" "$binary_dir" "$rg_bin" "$work/package"
archive="codex-package-$target.tar.gz"
archive_hash=$(sha "$work/package/$archive")
tools_hash=$(sha "$lock")
cargo_hash=$(sha "$root/codex-rs/Cargo.lock")
v8_hash=$(sha "$v8_dir/$v8_manifest")
rg_hash=$(sha "$rg_bin")
codex_hash=$(sha "$binary_dir/codex")
code_host_hash=$(sha "$binary_dir/codex-code-mode-host")
exec_server_hash=$(sha "$binary_dir/codex-exec-server")
cc_hash=$(sha "$cc_path")
cxx_hash=$(sha "$cxx_path")
cat > "$work/package/codex-build-receipt.json" <<RECEIPT
{
  "schemaVersion": 1,
  "sourceRevision": "$sources",
  "target": "$target",
  "libc": "musl",
  "compilerMode": "$mode",
  "rustToolchain": "$RUST_CHANNEL",
  "rustcRevision": "$RUST_COMMIT",
  "buildlibRevision": "$BUILDLIB_REV",
  "toolsLockSha256": "$tools_hash",
  "cargoLockSha256": "$cargo_hash",
  "forgeStoreMode": "$store_mode",
  "forgeSha256": "$forge_hash",
  "forgeBackendSha256": "$backend_hash",
  "rustCodegenScope": "linked target Rust crates; excludes prebuilt Rust std, host build scripts and proc-macros, and native C/C++ inputs",
  "nativeCcSha256": "$cc_hash",
  "nativeCxxSha256": "$cxx_hash",
  "v8ManifestSha256": "$v8_hash",
  "ripgrepSha256": "$rg_hash",
  "bwrapSourceTree": "$bwrap_tree",
  "bwrapSha256": "$CODEX_BWRAP_SHA256",
  "codexSha256": "$codex_hash",
  "codeModeHostSha256": "$code_host_hash",
  "execServerSha256": "$exec_server_hash",
  "archiveSha256": "$archive_hash"
}
RECEIPT

# All three files become visible in one rename on the destination filesystem.
handoff=$(mktemp -d "$parent/.codex-release.XXXXXXXX")
cp -p -- "$work/package/"* "$handoff/"
mkdir -- "$out" || die "cannot create release output: $out"
claimed=true
mv -T -- "$handoff" "$out"
claimed=false
printf 'Built %s (%s, rustc %s)\n' "$out/$archive" "$mode" "$RUST_COMMIT"
