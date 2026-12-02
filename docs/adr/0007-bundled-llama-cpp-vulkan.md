# Inference runs on a bundled llama.cpp with a Vulkan backend

The app bundles llama.cpp, run as a supervised sidecar process (ADR 0022), rather than requiring Ollama or LM Studio, so DMs install one app and download GGUF models inside it. Vulkan is the default GPU backend so NVIDIA, AMD and Intel GPUs all work. The cost is shipping and maintaining the GPU backend ourselves.
