# AI requires a GPU; the model is chosen from a fixed list by available VRAM

AI features require a GPU, but the rest of the app (graph, cards, canvas, session logging) runs on any machine. When a model loads, the app measures the free device-local VRAM of the chosen GPU and picks the largest tier that fits the budget: `min(4 GiB, 50% of that free VRAM)`. The budget covers the generation model, the embedding model, and their KV and compute buffers at the configured context length. A running model is never evicted; only new loads are refused. If no tier fits, AI is unavailable (there is no CPU fallback) and the rule-based fallbacks apply.

The tier list lives in `data/ai/model-tiers.json`, not in code. Every tier shares one embedding model, so changing tier never forces re-embedding. Every model carries its licence, which must be Apache-2.0 or MIT (ADR 0013). The engine validates the file on load. The schema, the measurements and the current tiers are in `docs/ai/model-tier-spike.md`.

Amended in Phase 3 ticket 02. The earlier "about 1.5 GB free" floor is replaced by "no tier fits the budget".
