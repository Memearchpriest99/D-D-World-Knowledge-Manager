# Inference runs on a bundled llama.cpp in a separate process, with CUDA and Vulkan backends

status: pending

The app ships llama.cpp rather than requiring Ollama or LM Studio, so DMs install one app. We use prebuilt llama.cpp binaries (not bindings compiled from source), so building the app needs no Vulkan SDK, CUDA toolkit or C++ toolchain. This is the working choice and is to be confirmed by a short spike before Phase 3. The user never downloads a model: the installer fetches the model and backend that match the user's GPU (ADR 0011).

**Backends.** CUDA and Vulkan are supported at v1: CUDA for NVIDIA, Vulkan for AMD and Intel (and as the fallback on NVIDIA). Metal is added later. The backend is chosen by the installer from the detected GPU.

**Testbench.** After the model download, the installer runs a short testbench on the local GPU to find the best inference parameters (for example offloaded layers, batch size and context length within the 4 GB cap of ADR 0010) and stores the result. If there is no usable GPU the testbench is skipped and AI is unavailable (ADR 0010).

**Separate process.** Inference runs in its own process that the app starts and talks to locally, never inside the Tauri core that holds the open World. A driver fault, GPU hang or out-of-memory crash can then end only the inference process: the World window, its data and undo stay intact, and the app reports AI as unavailable until the process is restarted. The process accepts connections from the app only, in keeping with ADR 0006.

The cost is shipping and updating the backend binaries ourselves.
