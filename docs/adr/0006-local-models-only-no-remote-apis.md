# AI features run only on local models, never remote APIs

status: completed

The app is free, so it makes no calls to paid or hosted LLM APIs; all generation and embedding runs on the user's own machine, using the GPU. Consequently there are no API keys to store, and hardware requirements and model distribution become the app's concern. When building a prompt, a per-call tickbox, off by default, lets the user choose to include DM Secrets; it also selects which embedding index retrieval searches (see ADR 0012).

## Enforcement

- **Content-security policy.** `src-tauri/tauri.conf.json` sets a strict policy: `default-src 'self'`, local scripts, styles, images (plus `data:`) and fonts, and `connect-src ipc: http://ipc.localhost`, which is only the app's own Tauri IPC (the Windows form of the IPC scheme). Objects, frames and form posts are off. Tauri streams (the lore assistant) arrive over IPC events, so they need nothing more. `devCsp` is the same plus the Vite dev server on `localhost:1420` (inline scripts for React refresh, and its websocket); it applies only to `tauri dev`. If the policy breaks something, the source is fixed (no inline script, remote font or remote image), the policy is not loosened.
- **Network allow-list check.** `npm run check:network` (a step of `scripts/check.sh`) fails when `fetch(`, `XMLHttpRequest`, `WebSocket` or `EventSource` appears in `src/`, or when a crate's own `Cargo.toml` declares a network client (reqwest, ureq, hyper, a tokio `net` or `full` feature and similar) and the crate is not on the allow-list. The allow-list is `model-delivery`, the only crate that downloads models. The check reads declared dependencies only: reqwest arrives transitively through tauri and is not flagged. Its self-test is `tests/ui/networkCheck.test.ts`, which builds fixtures with each forbidden call and each forbidden crate and expects a failure.
- **End-to-end proof.** `tests/e2e/csp.e2e.ts` has the real app request a local server from the page, as a fetch and as an image, and expects both blocked and the server to see nothing.
