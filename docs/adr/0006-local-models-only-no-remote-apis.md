# AI features run only on local models, never remote APIs

status: pending

The app is free, so it makes no calls to paid or hosted LLM APIs; all generation and embedding runs on the user's own machine, using the GPU. Consequently there are no API keys to store, and hardware requirements and model distribution become the app's concern. When building a prompt, a per-call tickbox lets the user choose whether DM Secrets are included; it also selects which embedding index retrieval searches (see ADR 0012).

## Known gaps

- Nothing enforces "no remote APIs". `src-tauri/tauri.conf.json` sets `"csp": null`, so the webview may make network requests, and no check in `scripts/check.sh` rejects an HTTP client or a hosted-LLM dependency. Only review stops one being added.
- The Secrets tickbox has no stated default. Whether DM Secrets are included in a prompt unless the DM opts in, or excluded unless they opt in, is undecided.
