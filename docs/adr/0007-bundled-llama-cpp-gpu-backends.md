# Inference runs on a bundled llama.cpp in a separate process, with CUDA and Vulkan backends

status: pending

The app ships llama.cpp rather than requiring Ollama or LM Studio, so DMs install one app. We use prebuilt llama.cpp binaries (not bindings compiled from source), so building the app needs no Vulkan SDK, CUDA toolkit or C++ toolchain. The spike confirmed it in Phase 3 (ticket 03). The user never downloads a model: the installer fetches the model and backend that match the user's GPU (ADR 0011).

**Backends.** Phase 3 ships Vulkan, which runs on NVIDIA, AMD and Intel GPUs (the GPU picker is in ADR 0022). CUDA for NVIDIA remains planned; Metal later. The CUDA runtime libraries may be redistributed under NVIDIA's own licence, on the conditions in ADR 0013, and `nvcuda.dll` always comes from the user's driver. The installer fetches the backend with the models (ADR 0011).

**Self-test.** The first time a model loads on a GPU, a short self-test loads the embedding model, embeds a string and generates a few tokens, so a broken driver is caught and logged early (ADR 0021). Parameters come from the tier data file and the 50% budget rule (ADR 0010), not a per-machine benchmark. If there is no usable GPU AI is unavailable (ADR 0010).

**Separate process.** Inference runs in its own supervised sidecar process (ADR 0022) that the app starts and talks to locally, never inside the Tauri core that holds the open World. A driver fault, GPU hang or out-of-memory crash can then end only the inference process: the World window, its data and undo stay intact, and the app reports AI as unavailable until the process is restarted. The process accepts connections from the app only, in keeping with ADR 0006.

The cost is shipping and updating the backend binaries ourselves.
