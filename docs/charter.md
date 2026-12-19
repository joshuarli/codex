# Codex Fork Charter

A small Codex for people and agents who work in terminals. Keep the real
interfaces used by the fleet, remove vendor distribution and distractions, and
dogfood fleet components where they can prove parity. A dependency, process, or
compatibility path has to earn its place. The
[Fleet Creed](https://github.com/laputa-systems/stuff/blob/main/docs/charter.md)
sets the wider direction; this document owns the fork's product choices.

## Keep

- The interactive CLI, native sessions/resume/export, headless `exec`/resume
  JSONL and exit behavior, login status, and configured provider behavior.
  Keep the launcher's version format: `codex-cli X.Y.Z` with an optional
  non-space suffix, not a separate provenance phrase.
- Embedded sessions and foreground `app-server --stdio`, including its
  experimental-API handshake. The `usr` API launcher calls both that transport
  and `exec`; its shim also passes explicit `--remote` through. Keep
  `--no-daemon` accepted by old launchers even when embedded is the default.
  Preserve retained queue/session semantics; do not silently redirect requests.
- Operational model and rate-limit messages, local shortcuts, explicit
  update/doctor, browser/MCP and production code-mode paths, and their tests.
  Preserve authentication, keyring, approvals, sandbox, transport/TLS and
  privilege checks. Keep the V8 sandbox canary, dependency provenance, licenses
  and notices. Existing behavior takes precedence over a smaller diff or binary.

## Keep out on rebase

- Vendor announcements, promotion and discovery copy, automatic TUI release
  polling, decorative composer animation, and external-agent import UI/backend.
  Keep native import-independent session behavior and retained protocol types;
  retired external-import RPCs return method-not-found.
- The unused thread-manager sample, parallel Nix packaging, upstream issue and
  marketing machinery, Windows/Intel macOS distribution, and the vendor tag
  publishers (npm, WinGet, R2, DotSlash release, site and SDK publishing).
  Keep build/test tooling that still supports retained use, including any
  development-only DotSlash or SDK tooling with a real consumer.
- The draft retires persistent local app-server and remote-control daemon
  startup, restart, self-update, and managed-runtime entry points. Keep the
  embedded and foreground servers, explicit remote connections, and the narrow
  legacy compatibility needed for endpoint clients, safe stop/version, and
  queue/archive safety. Do not restore background startup during a rebase. The
  draft is not release-qualified: its foreground/retired-route and PTY runtime
  checks still need to run against the exact candidate.

Implementation detail stays in the code and the exact review diff. For the
initial [fork draft #2](https://github.com/joshuarli/codex/pull/2), changes on
the draft are not changes on `main`, and a component test is not a release
qualification.

## Release and dogfood boundary

- Support Linux x86-64 and arm64 with **static musl** plus Apple Silicon macOS.
  Keep the v1 standalone archive layout and the CLI, code-mode host, executor,
  ripgrep, and digest-bound Linux bubblewrap. Hash the finalized vendored
  helper before compiling the CLI, and package those same bytes. Static ELF
  checks and source/tool/input receipts are both required; ELF alone does not
  prove musl. No vendor or new automatic publisher.
- Use the [pinned fleet release recipe](install.md) and Buildlib inputs. Forge
  is preferred for Linux target Rust and must run without silent LLVM fallback.
  The explicit LLVM reference is separately labeled; do not claim it, host
  proc macros, prebuilt Rust std, or native V8/C++ as Forge output.
- Pinned Smolith currently powers only the standalone file-search helper.
  The owned fastwebsockets [loopback probe](../scripts/fleet-websocket-interop)
  is evidence, not a production transport switch. Before replacing the current
  transport, prove retained TLS/proxy, compression, limits and cancellation.

## Refresh from upstream

1. Fetch and record exact fork and upstream tips and their merge base. Use a
   clean review branch; never force-push the fork default branch. Read this
   charter first and inspect the incoming range by change.
2. Replay compatible fixes, or port only the relevant code and tests with
   upstream SHAs when a mixed change reintroduces retired surfaces. Review
   `git range-diff` and the net diff against the prior fork head. Check entry
   points, dependencies, assets, and release workflows, not just deleted paths.
   Keep fork changes in this fork; do not open upstream PRs.
3. Check the exact pushed candidate: targeted retained CLI/version and JSONL
   tests, foreground stdio and explicit remote, affected safety/approval and
   offline fixtures, locked dependency/build checks, and package layout.
   For release/compiler changes require receipts and native builds/tests for
   each touched shipping target and a real launcher replay. Mark cross-links,
   fixtures, unrun gates and actual native runs separately. Do not promote
   on assumptions or silently change a decision during a rebase.
4. Stamp the version in one place: `[workspace.package] version` in
   `codex-rs/Cargo.toml` and the matching workspace entries in
   `codex-rs/Cargo.lock`, as upstream release branches do. Use the plain
   `X.Y.Z` of the newest stable upstream `rust-vX.Y.Z` tag whose branch
   point (merge-base with upstream `main`) is contained in the fork base;
   the `usr` launcher refuses `0.0.0` and anything below 0.173.0. Currently
   0.179.0 (branch point `809ed3d5e4d4`).
