# AI requires a GPU; the model is chosen from a fixed list by available VRAM

status: completed

AI features require a GPU, but the rest of the app (graph, cards, canvas, session logging) runs on any machine. When a model loads, the app measures the free device-local VRAM of the chosen GPU and picks the largest tier that fits the budget: `min(4 GiB, 50% of that free VRAM)`. The budget covers the generation model, the embedding model, and their KV and compute buffers at the configured context length. A running model is never evicted; only new loads are refused. If no tier fits, AI is unavailable (there is no CPU fallback) and the rule-based fallbacks apply.

The tier list lives in `data/ai/model-tiers.json`, not in code. Every tier shares one embedding model, so changing tier never forces re-embedding. Every model carries its licence, which must be Apache-2.0 or MIT (ADR 0013). The engine validates the file on load. The schema, the measurements and the current tiers are in `docs/ai/model-tier-spike.md`.

The tier is chosen in two steps. Before a load, each tier's footprint from the file is compared with the budget. After the load, the sidecar's measured use is checked against the budget, and a tier that measures over it is unloaded and the next smaller one is tried. When a tier smaller than the largest is used because of the budget, the DM is told, naming the GPU and its available memory. A hidden developer setting can lower the budget, never raise it. How free memory is measured and how the default GPU is picked are in ADR 0022.

Amended in Phase 3 ticket 02. The earlier "about 1.5 GB free" floor is replaced by "no tier fits the budget". Amended again in ticket 03: verification after load, the smaller-tier notice and the developer override.

## Known gaps

- The README's "about 1.5 GB free" floor and "4 GB total" wording predate this decision; the ADR wins.
- Whether an integrated GPU's shared memory counts as VRAM follows ADR 0022's picker rules and is shown to the user as an "integrated, shares system memory" flag.
