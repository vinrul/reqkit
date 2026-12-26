# Third-Party Notices & Attribution

## Upstream Rustman Crates

ReqKit embeds selected domain, persistence, scripting, format, and HTTP/WebSocket crates from [Rustman](https://github.com/rust-man-org/rustman) under `crates/upstream/`:

- `crates/upstream/rustman-core`
- `crates/upstream/rustman-formats`
- `crates/upstream/rustman-http`
- `crates/upstream/rustman-script`
- `crates/upstream/rustman-store`
- `crates/upstream/rustman-testkit`

- **Upstream repository:** `https://github.com/rust-man-org/rustman`
- **Base commit:** `70cb8db` ("Harden updater, WebSocket and import paths")
- **License:** MIT License, Copyright (c) 2026 Animesh Chaudhri

### Local Modifications to Upstream Crates

- `crates/upstream/rustman-http/src/websocket.rs`: Added `connect_with_client(...)` so mobile platforms (Android/iOS) can supply a `reqwest::Client` configured with `webpki-roots` and user network preferences (timeout, TLS version).
- `crates/reqkit-app/src/source.rs`: Adapted directly from upstream Rustman `src/services/source.rs` so ReqKit does not depend on desktop Rustman's `src/` tree.

## Bundled Fonts

Located in `assets/fonts/` (full license text in `assets/fonts/LICENSE`):

- **Noto Sans** — SIL Open Font License 1.1
- **JetBrains Mono** — SIL Open Font License 1.1
