# Inference runs on a bundled llama.cpp with a Vulkan backend

status: pending

The Tauri core embeds llama.cpp (via Rust bindings) rather than requiring Ollama or LM Studio, so DMs install one app and download GGUF models inside it. Vulkan is the default GPU backend so NVIDIA, AMD and Intel GPUs all work. The cost is shipping and maintaining the GPU backend ourselves.
