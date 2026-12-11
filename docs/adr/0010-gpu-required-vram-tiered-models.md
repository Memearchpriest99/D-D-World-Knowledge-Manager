# AI requires a GPU; the model is chosen from a fixed list by available VRAM

status: pending

AI features require a GPU, but the rest of the app (graph, cards, canvas, session logging) runs on any machine. At startup the app measures available VRAM and picks a model from a curated list. The 4 GB cap covers total GPU use (generation model + embedding model + KV cache at the configured context length), so the list is roughly three tiers of 1B to 4B-class 4-bit models, with an "AI unavailable" floor below about 1.5 GB. The list lives in a data file, not in code. The GPU backends are in ADR 0007, the installer that fetches the matching tier is ADR 0011, and the licence rule for the list is ADR 0013. The README's candidate table holds the current tier thresholds.

## Known gaps

- "Available" is undecided: free VRAM (which other software changes, and which needs a budget query such as VK_EXT_memory_budget) or total device-local memory. Behaviour when it changes between startup and model load is unspecified.
- Whether an integrated GPU's shared memory counts as VRAM is undecided.
- The context length that fixes the KV cache size is not chosen, so the 4 GB cap cannot yet be checked.
- The data file's name and format are not defined.
