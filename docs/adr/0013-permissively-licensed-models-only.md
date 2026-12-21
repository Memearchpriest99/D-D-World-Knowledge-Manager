# Only Apache-2.0 or MIT models may be redistributed; NVIDIA's CUDA runtime is the one licensed exception

status: pending

What is missing: the end-user terms wording (condition 4), which needs the DM's wording and is not written. The owner for reports to NVIDIA (condition 5) is named: Guy Chen. The licence screen is built (ticket 32, see Status after ticket 32). Also open: the legal reading of the CUDA set and its upload (see Status after ticket 20). The Qwen generation models' licence texts are pinned and placed beside them (ticket 17). Model licence checks are built (`crates/world-engine/src/model_tiers.rs`, `crates/model-delivery/src/manifest.rs`).

We host the model files as release assets of a public Apache-2.0 project and our installer redistributes them, so the model list may only contain Apache-2.0 or MIT licensed models, with the licence recorded beside each entry. Models with custom licences that restrict redistribution or demand attribution UI are excluded, even if stronger.

**Which licence counts.** Many GGUF files are quantised and published by a third party. Both the upstream model's licence and the repackager's stated licence must be Apache-2.0 or MIT, and both are recorded when a file is pinned.

**Notices ship with the model.** Apache-2.0 and MIT require the licence text and notices to travel with redistributed copies. The installer places them beside each installed model, and the app lists them in its licence screen.

**Scope.** The Apache-2.0 or MIT rule covers model weights. The inference backend binaries are ADR 0007's concern, with one exception to the rule's spirit, set out next: the CUDA runtime libraries.

## Exception: NVIDIA's CUDA runtime, under NVIDIA's own licence

The CUDA runtime libraries are not Apache-2.0 or MIT. They are under the NVIDIA Software License Agreement and CUDA Toolkit Supplement (the "CUDA EULA"). We allow redistributing them, and only them, under that licence, provided we meet every condition below. This exception covers the listed libraries only. It does not relax the model rule, and it adds no other non-permissive component.

Section numbers refer to the CUDA EULA as published at <https://docs.nvidia.com/cuda/eula/index.html> (read for this ADR on 2026-12-12, page headed v13.5). The pinned CUDA version is recorded with the pinned files, and this section is re-read whenever it changes (see Known gaps).

**What the licence allows.**

- **Commercial and free distribution alike.** The EULA does not separate commercial from non-commercial distribution. §1.1.1 grants a non-exclusive, non-transferable licence to distribute the portions of the SDK that the EULA marks distributable, in object-code form, as part of a software application. §1.1.2 sets the conditions, and charging or not charging for the application is not one of them. Our app is free; the same terms would apply if it were sold.
- **Which files.** Only those in Attachment A, "Redistributable Software" (§2.6), including their versioned names. The ones we would use on Windows are `cudart` (CUDA Runtime), `cublas` and `cublasLt` (cuBLAS), as `cudart64_<ver>.dll`, `cublas64_<ver>.dll` and `cublasLt64_<ver>.dll` style files. Attachment A lists further libraries (cuFFT, cuSPARSE, cuSOLVER, cuRAND, NVRTC, NPP and others); we ship one only if the pinned llama.cpp CUDA build needs it and it is in Attachment A.
- **The driver is not ours to ship.** `nvcuda.dll`, the CUDA driver library on Windows, is not in Attachment A. It comes with the user's NVIDIA display driver, so we never bundle it. The same holds for `nvml.dll`, NVIDIA's management library, which the app reads for device memory (ticket 25). A machine without a working NVIDIA driver falls back to Vulkan (ADR 0007).
- **NVIDIA GPUs only (§2.1).** The SDK may be used only in systems with NVIDIA GPUs, so the CUDA files are installed only on a machine where the GPU picker (ADR 0022) found an NVIDIA GPU.

**What the licence requires of us (the conditions we accept).**

1. **Material additional functionality (§1.1.2(1)).** The libraries ship inside this app, which does far more than they do. We never publish them as a standalone package, and we do not distribute the SDK "as a stand-alone product" (§1.2(2)).
2. **Only our app touches them (§1.1.2(2)).** They are installed in the app's private engine folder (ADR 0011), not on the system path or any shared location, and nothing else is documented as using them.
3. **No tampering (§1.2(1)).** We do not reverse engineer the libraries, modify them, or remove copyright or proprietary notices.
4. **Terms for our users (§1.1.2(5)).** Our end-user terms must be consistent with the CUDA EULA and protect NVIDIA's intellectual property and our users' privacy and legal rights. The licence screen says the app includes NVIDIA CUDA runtime libraries under NVIDIA's licence and links to it.
5. **Enforce and report (§1.1.2(6)).** We tell NVIDIA of any distribution we learn of that does not comply, and we enforce our terms against anyone who receives the files from us.
6. **Notices travel with the files.** Attachment B (§2.7) lists third-party notices, including BSD-type and MIT notices for code inside cuBLAS, that must be reproduced in binary redistributions. The installer places NVIDIA's licence text and the Attachment B notices that apply to the shipped libraries beside them, and the app lists them in its licence screen, as for models.
7. **No copyleft contamination (§1.2(5)).** We must not use the SDK in a way that makes it subject to an open-source licence that requires source disclosure, licensing of derivatives, or redistribution at no charge. We do not link the libraries into our own code: they are loaded by the prebuilt llama.cpp sidecar (ADR 0022), a separate process. Our own Apache-2.0 licence stays on our own code only, and our licence text says it does not extend to the NVIDIA files.
8. **We carry the indemnity (§1.2(7)).** We agree to defend and hold NVIDIA harmless for claims arising from use outside the scope of the EULA or in breach of it. NVIDIA gives no warranty, and its liability is capped at US$10.00 (§1.4, §1.5). That is why the conditions above are treated as binding, not advisory.

**Not clear from the EULA, so we take the cautious reading.**

- **An Apache-2.0 project shipping the files.** §1.1.6 allows using the SDK to develop and test applications under OSI-approved licences, and §1.2(5) bars only licences with the effects in item 7. The EULA does not say outright that an Apache-2.0 installer may carry the Attachment A files. We read it as allowed, because the files stay separate, unmodified and under NVIDIA's own licence. Before the first CUDA release, someone with legal competence confirms that reading. If it fails, we fall back to the options under "Fallback".
- **A runtime-only zip.** llama.cpp publishes its CUDA runtime DLLs as separate `cudart-llama-bin-win-cuda-*` archives. A DLL-only archive is the pattern §1.1.2(1) and §1.2(2) are most likely to restrict. We do not republish that archive as a release asset on its own: we repackage the files inside our installer's engine asset, with the notices above.
- **Dates.** The page shows two dates (agreement last updated 2026-01-26, page footer 2026-12-03). We record the version and the date we read it.

**Fallback.** If the conditions cannot be met, the installer does not bundle the libraries. It sends the user to NVIDIA's own download or uses the user's installed CUDA runtime, and CUDA is used only when those are present. Vulkan stays the default (ADR 0007).

This reading is the project's working interpretation of NVIDIA's text, not legal advice.

**Status after ticket 20 (2026-12-18).** The pinned CUDA version is 13.5. The EULA was read again on 2026-12-18 (the page says "Last updated: January 26, 2026" and its footer "Last updated on Dec 03, 2026"). The Attachment A files shipped are `cudart64_13.dll`, `cublas64_13.dll` and `cublasLt64_13.dll`, and the validator's prefixes match them. The NVIDIA licence text and the Attachment B notices are pinned as manifest entries beside the runtime (`bin/cuda/LICENSE-NVIDIA-CUDA-EULA.txt` and `bin/cuda/LICENSE-NVIDIA-ATTACHMENT-B.txt`), so the installer places them with the files. Attachment B is included whole, not filtered to the three shipped libraries, which is the cautious reading. Still open for the DM or legal review: condition 4 (the end-user terms and the licence screen, which does not exist yet), condition 5 (a named owner for reports to NVIDIA), the legal reading that an Apache-2.0 project may carry the Attachment A files (see above), and the upload of the CUDA set. The CUDA 13.5 build's minimum driver is branch R620 (NVIDIA release notes, Table 2).

**Status after ticket 32 (2026-12-18).** The licence screen is in Settings, in the Licences section, on the World screen and the start screen. It lists every component the app ships: the app and the two fonts from the installer's notices, and each engine and model from the manifest, with its licence names, its source and its notice texts. A text opens read-only on demand. A notice not on disk shows as missing and a changed one as damaged; with no model installed the installer's own components and every model notice are still listed. Terms: the screen shows the DM's `end-user-terms.txt` from the app data folder when it is present and not blank, and a plain placeholder when it is not. The app ships no terms wording of its own. Still for the DM: the terms wording (condition 4), a link to NVIDIA's licence (see Known gaps), and a named owner for NVIDIA reports (condition 5).
## Known gaps

- Nothing re-checks a pinned model's upstream licence after it is pinned; a later upstream licence change is noticed only by review.
- Nothing re-checks the CUDA EULA after it is pinned. NVIDIA may revise it, and the Attachment A file list changes between CUDA versions. Each CUDA bump needs the file list and Attachment B notices re-read.
- Condition 4 (user terms): the licence screen exists (ticket 32) and its Terms section shows the DM's `end-user-terms.txt` when present. The wording is the DM's and is not written. Also open: the screen does not link NVIDIA's licence, because the NVIDIA EULA and Attachment B notices carry no source URL in `data/ai/model-assets.json`; the URL is the one above, and adding it to the manifest is a DM decision.
- Condition 5 (a named owner for reports to NVIDIA): the DM named Guy Chen as the owner on 2026-12-21.
- The licence screen reads the installer's notices from the app's resource folder. A dev build reads them from `target/` because Tauri copies the resources at build time, so after editing a notice file rebuild the app before checking the screen.
