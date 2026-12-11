# Only Apache-2.0 or MIT models may be redistributed

status: pending

We host the model files as release assets of a public Apache-2.0 project and our installer redistributes them, so the model list may only contain Apache-2.0 or MIT licensed models, with the licence recorded beside each entry. Models with custom licences that restrict redistribution or demand attribution UI are excluded, even if stronger.

**Which licence counts.** Many GGUF files are quantised and published by a third party. Both the upstream model's licence and the repackager's stated licence must be Apache-2.0 or MIT, and both are recorded when a file is pinned.

**Notices ship with the model.** Apache-2.0 and MIT require the licence text and notices to travel with redistributed copies. The installer places them beside each installed model, and the app lists them in its licence screen.

**Scope.** This rule covers model weights. The inference backend binaries are ADR 0007's concern; the CUDA runtime libraries are under NVIDIA's own licence, not Apache-2.0 or MIT, so ADR 0007 must decide how they are obtained (for example from the user's installed driver or NVIDIA's own download) rather than redistributed by us.

## Known gaps

- Nothing re-checks a pinned model's upstream licence after it is pinned; a later upstream licence change is noticed only by review.
