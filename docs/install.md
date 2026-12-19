## Installing & building

### System requirements

| Requirement                 | Details                                   |
| --------------------------- | ----------------------------------------- |
| Operating systems           | Apple Silicon macOS or x86-64/arm64 Linux |
| Git (optional, recommended) | 2.23+ for built-in PR helpers             |
| RAM                         | 4-GB minimum (8-GB recommended)           |

### Build from source

```bash
# Clone the repository and navigate to the root of the Cargo workspace.
git clone https://github.com/joshuarli/codex.git
cd codex/codex-rs

# Install the Rust toolchain, if necessary.
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
source "$HOME/.cargo/env"
rustup component add rustfmt
rustup component add clippy
# Install helper tools used by the workspace justfile:
cargo install --locked just
# DotSlash fetches pinned development tools such as buildifier on first use.
cargo install --locked dotslash
# Install nextest for the `just test` helper.
cargo install --locked cargo-nextest

# Build Codex.
cargo build

# Launch the TUI with a sample prompt.
cargo run --bin codex -- "explain this codebase to me"

# After making changes, use the root justfile helpers (they default to codex-rs):
just fmt
just fix -p <crate-you-touched>

# Run the relevant tests (project-specific is fastest), for example:
just test -p codex-tui
# `just test` runs the test suite via nextest:
just test
# Avoid `--all-features` for routine local runs because it increases build
# time and `target/` disk usage by compiling additional feature combinations.
```

### Build a static-musl Linux release candidate

On a **native musl** x86-64 or arm64 build host, prepare the exact
`nightly-2026-11-09` musl rustc/Cargo, a native musl C/C++ toolchain with
static build dependencies, and an offline Cargo source cache for the checked-in
lock. Stage the target's upstream Rusty V8 archive, Rust bindings and original
pinned checksum manifest in one directory (the existing
`setup-rusty-v8` action documents the filenames). Then run from a clean checkout:

```sh
BUILDLIB_ROOT=/path/to/pinned/buildlib \
FLEET_RUST_BIN=/path/to/nightly-2026-11-09/bin \
CARGO_HOME=/path/to/prepared/cargo-home \
  scripts/build-fleet-codex.sh x86_64-unknown-linux-musl /path/to/pinned-v8 ../candidate-amd64
```

The entry point uses Buildlib revision `251b059ba139c87f4e0b7c41ada8b852d32357c4`
and its XSH installer to acquire the Forge and ripgrep packages in
`.github/tools.lock.json`. It verifies the V8 inputs without downloading them.
It requires Rust commit `5b7b37aefcb5b2fba3c2392bc9065b9e4602d494`, the
release's matching nightly; normal upstream development stays on the
repository's stable Rust pin.

The compiler-host proc macros can require the native musl `libgcc_s` from
that Rust distribution's host environment even with the GCC-free fleet
Clang/LLD driver. It must not be bundled in the static target package.

For a cold workspace, the pinned nightly can hydrate Git dependencies with
Cargo's supported shallow mode without substituting any pinned sources:

```toml
# In the dedicated CARGO_HOME/config.toml used by both fetch and build:
[unstable]
git = "shallow-deps"
```

Run `cargo fetch --locked --target x86_64-unknown-linux-musl` from `codex-rs`
with that nightly and Cargo home. This still checks out the exact locked Git
commits and their declared submodules, including Rusty V8's sources.

For a disconnected build, set `FLEET_TOOL_ARCHIVES` to a directory holding the
release archives named in `.github/tools.lock.json` and `FLEET_XSH_BIN` to the
XSH executable pinned by that Buildlib checkout. Buildlib validates and
extracts the same archive bytes from local files with no tool download. The
bundled bubblewrap always uses the checked-in source; its build must report
the expected version before the final helper digest is embedded.

For long or resumed Forge runs, optionally set `FLEET_FORGE_STORE` to an
existing mode-0700 directory owned by the build user. It uses Forge's native
private content-addressed cache; target outputs are still assembled from a new
build directory and pass the same static linkage and provenance checks.

Forge is the default, with `--no-llvm-fallback` for linked target Rust units.
Use `--llvm-reference` only to compare the same target and nightly through
stock Cargo; the receipt labels this separately. Prebuilt Rust std and V8,
native C/C++ and compiler-host code are not claimed as Forge codegen. The
script finalizes and hashes `bwrap` before building the CLI, rejects dynamic
executables in the assembled package, and emits `codex-build-receipt.json` with
the archive hash, source, tool, lock and input digests. Neither mode publishes.

The prebuilt assembly command below emits no source build receipt. A static ELF
alone is not evidence of musl provenance; do not promote a prebuilt assembly
without the source receipt and native qualification. The Linux release recipe
is a candidate until full builds and replay pass on **both** architectures.

### Assemble a prebuilt fleet candidate

The fleet targets are `x86_64-unknown-linux-musl`,
`aarch64-unknown-linux-musl`, and `aarch64-apple-darwin`. There is no tag
publisher in this fork. From a qualified build's staged output, assemble one
installer-compatible artifact without publishing it:

```sh
# On Linux, export the exact digest from the build receipt first.
CODEX_BWRAP_SHA256="$built_bwrap_digest" scripts/package-fleet-codex.sh \
  x86_64-unknown-linux-musl /path/to/bin /path/to/rg ./candidate-amd64
```

Use fleet-pinned GNU tar, gzip and sha256sum, Python 3, and readelf for Linux or
lipo for macOS. Inputs are `codex`, `codex-code-mode-host`,
`codex-exec-server`, `rg`, and `bwrap` (Linux only). The last step before
compiling Codex on Linux is to finalize `bwrap`, hash its bytes and pass the
digest as `CODEX_BWRAP_SHA256` so Codex embeds it. Stage those same bytes and
pass the same digest to this packager. macOS inputs are already signed when
signing is required; the packager does not strip or re-sign them.

The new output directory contains `codex-package-<target>.tar.gz` and
`codex-package_SHA256SUMS`. The v1 layout is the same as the current upstream
`usr` installer contract. This command does not build, download, validate
runtime behavior, publish, or change the installer pin. Static ELF checks
cannot establish the libc implementation by themselves; keep the exact build
receipt and run artifact qualification before promotion.

## Tracing / verbose logging

Codex is written in Rust, so it honors the `RUST_LOG` environment variable to configure its logging behavior.

By default, each TUI launch writes its own plaintext diagnostics under `$CODEX_HOME/log/tui/`. Each run keeps its two most recent files, up to 1 MiB each. At startup the TUI removes runs that have been inactive for 72 hours. These files exclude embedded app-server events and spans and use a fixed filter, so `RUST_LOG=off` does not disable them.

Setting `log_dir` moves these files to `<log_dir>/tui/` and enables an additional `codex-tui.log` that honors `RUST_LOG`.

```bash
codex -c log_dir=./.codex-log
tail -F ./.codex-log/codex-tui.log
```

The non-interactive mode (`codex exec`) defaults to `RUST_LOG=error`, but messages are printed inline, so there is no need to monitor a separate file.

See the Rust documentation on [`RUST_LOG`](https://docs.rs/env_logger/latest/env_logger/#enabling-logging) for more information on the configuration options.
