# AI features run only on local models, never remote APIs

status: pending

The app is free, so it makes no calls to paid or hosted LLM APIs; all generation and embedding runs on the user's own machine, using the GPU. Consequently there are no API keys to store, and hardware requirements and model distribution become the app's concern. When building a prompt, a per-call tickbox lets the user choose whether DM Secrets are included; it also selects which embedding index retrieval searches (see ADR 0012).
