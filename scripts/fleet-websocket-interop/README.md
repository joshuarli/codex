# Fleet WebSocket interoperability

A standalone, opt-in compatibility probe. It does not change any published Codex binary, workspace dependency, endpoint, transport policy, TLS setting, or runtime default.

```sh
cargo test --locked --manifest-path scripts/fleet-websocket-interop/Cargo.toml
```

Build with the compiler pinned in `codex-rs/rust-toolchain.toml`. The only runtime sockets are ephemeral IPv4 loopback listeners. No credentials, daemon, provider, TLS, proxy, or WebSocket extension is required or exercised. Cargo uses the lockfile and the Git pins below for initial dependency retrieval; add `--offline` after they are cached.

- Candidate: Smolith `a624e7456809afeb2231e02c85ae2f3672328581`, through the h12tiny WebSocket client and its `laputa-fastwebsockets-futures-lite` frame implementation.
- Comparator: the Codex workspace's tokio-tungstenite `7a920470d62138955446b64220c7609e46ad770e` and its tungstenite `e19950ef7828cb311e6d51a6bedcebf0192e055c`.
- The same comparator server exercises both clients. It checks app-server-shaped initialization text, reassembly of a UTF-8 character split across frames with intervening Ping/Pong, a 64 KiB binary batch, and the normal close code and reason in both directions. The clients' transcripts must match byte for byte.

## What would earn a production seam

Use the retained dialer for routing and TLS. The current Codex connector also carries typed HTTP rejection status/headers, proxy and custom CA behavior, and negotiated extensions. The Responses route enables permessage-deflate; app-server remote transport has its own negotiated zstd layer. The diagnostic probe doesn't exercise any of those. The donor's frame/message limit is one shared exclusive value; the Codex comparator independently supports frame and message limits. Deliberately preserve both on any candidate production seam. Also test cancellation during automatic Pong/Close writes: the donor's send callback must not emit a partial frame it would later retry as a whole.

Do not swap the shared connector or claim a performance improvement based on this probe. Start with one already-plain loopback-only path and prove its message bounds, cancellation and shutdown, while retaining the current production path for everything else.
