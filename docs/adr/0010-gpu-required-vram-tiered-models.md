# AI requires a GPU; the model is chosen from a fixed list by available VRAM

status: pending

AI features require a GPU, but the rest of the app (graph, cards, canvas, session logging) runs on any machine. At startup the app measures free VRAM and picks a model from a curated list. The 4 GB cap covers total GPU use (generation model + embedding model + KV cache at the configured context length), so the list is roughly three tiers of 1B to 4B-class 4-bit models, with an "AI unavailable" floor below about 1.5 GB free. The list lives in a data file, not in code.
