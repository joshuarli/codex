# Fleet Codex fork

Purpose: make the retained coding harness smaller and faster without changing
what its real consumers depend on. Product pruning starts after executable
parity, not just a crate count. Preserve the Apache-2.0 license, notices,
account enforcement, the existing trust/sandbox/approval boundaries and honest
error reporting. Track upstream fixes selectively; no upstream submissions.

## Baselines (2026-12-18 UTC)

| Comparator | Revision and artifact | Verified here |
| --- | --- | --- |
| Upstream source and initial fork main | `openai/codex` and `joshuarli/codex` at `f5a2ea15a858a37d3c31a9430cebd580b4164969`, pinned Rust `1.99.1` | Exact refs and offline Cargo metadata inspected (182 workspace members; the new CLI test target is discovered). Not source-built; fork main had no CI receipts. Upstream exact [blocking CI](https://github.com/openai/codex/actions/runs/50393110536) is not an all-pass receipt. |
| Official published CLI | `rust-v0.179.0`, commit `def35dcf1e9d26e96d542cbe87d9db15d088cb6b`, x86-64 musl `codex-x86_64-unknown-linux-musl.zst` | Archive SHA256 `41ab5ebc88aabcbb53c854431142fbff32feb89a575f8a4a69699ed516a6fb6e`; executable SHA256 `edfc602904a8b44824d8741ee1c38574ba880734157e17181de72aa56deac316`; 313,966,136 bytes, stripped static PIE, no ELF interpreter or needed dynamic libraries. Actual binary reports `codex-cli 0.179.0` and exposes execution/resume JSONL and last-message flags; empty piped input exits 1, writes no JSONL and prints `No prompt provided via stdin.`. |
| Installed on managed hosts | `usr` observed at `3cb023796bb222dbc3f7b5d32854d6926875aa1a` | Installer chooses GitHub's rolling latest standalone bundle. The official current release is a reproducible comparator, **not** a receipt for any host's installed bytes. Inventory a designated host before deployed-release comparisons. |

Do not compare a source build to a different release without stating the
difference. No client startup or provider-latency speedup is claimed.

## First retained compatibility slice

The production entry point is `codex`, not the internal `codex-exec` binary.
The opt-in `fleet_headless_replay` test reuses the upstream Responses SSE
fixture helpers and checks the shape consumed by
[`agent-run`](https://github.com/joshuarli/usr/blob/3cb023796bb222dbc3f7b5d32854d6926875aa1a/docs/agent-run.md)
and the bridge: stdin in, nonempty `thread.started` session ID, a read-only
tool call whose stdout is replayed to the model, terminal success and final text
in JSONL, and the exact last-message file. Two loopback requests run with
an isolated home and no credentials. The test starts no shared daemon and
runs no live provider call. It tests neither account sign-in nor session
persistence; those require separate fixtures/canaries.

On a qualified Linux host from the repository root:

```sh
cd codex-rs
cargo test --locked -p codex-cli --test fleet_headless_replay
cargo test --locked -p codex-cli --test fleet_headless_replay \
  fleet_headless_sse_tool_turn -- --ignored --exact
```

The first command checks the no-input failure without a provider. To replay
against a known released binary, pass its absolute path in
`CODEX_FLEET_REPLAY_BIN`. The ordinary sandbox is part of the contract; the
model/tool replay is opt-in until a runner is qualified, never silently skipped when selected. A local smoke
using the published comparator and a loopback fixture stopped before any
model request: the cloud host's protected daemon rendezvous directory was
not available with Codex's required ownership/mode. This is an environment
blocker, not a passing model/tool turn. Do not relax the sandbox or change
host socket permissions to make the smoke pass. Run on an ordinary host
that supports the unmodified Linux sandbox and keep the full receipt before
using this check to green-light deletion.

## Next gates

1. Make the native Linux control green on the untouched pin; run the same
   replay with the official and candidate binaries before retiring code. Keep
   the default CLI, upstream notices, current manifests and lockfile intact.
2. Extend the contract along actual `usr` seams: resume and terminal errors;
   project/skill discovery, hooks, retained MCP and host-scoped registrations;
   native browser and the Apple Silicon `node_repl` companion; native
   subagents and existing JSONL consumers. Verify the installer/rollback only
   in a scratch home. An omitted integration is not proof that it is removable.
3. Establish headless/TUI current overhead with local replay, distinct from
   inference and networking. Delete an independent unused subsystem only after
   the relevant parity check exists. Measure the first Linux musl build
   on the fleet's normal toolchain; work on Forge, kache and other producers
   from concrete integration failures, not by blocking the initial baseline.

This checkpoint makes no installs, live account changes, system configuration
changes, rollouts or release promotions.
