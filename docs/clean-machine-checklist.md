# Clean-machine checklist (installer and model delivery)

What is proven by tests, and what only a person on a clean machine can prove. Rules: ADRs 0007, 0010, 0011, 0013.

## Proven by automated tests (run by `scripts/check.sh`)

- Tier choice: the largest tier that fits half the free VRAM, never above the hard cap; a tier fits exactly at its minimum free VRAM; less memory picks the small tier; no tier and no GPU install nothing; the GPU the DM chose decides (`crates/inference/tests/tiers.rs`, `install_tier.rs`).
- The tier file and the pinned asset manifest are validated: licences, sizes, checksums, footprints, every tier delivered (`crates/world-engine/tests/model_tiers.rs`, `crates/model-delivery/tests/manifest.rs`, `plan.rs`).
- Download: resume, checksum failure and retry, nothing installed until the checksum matches, logging (`crates/model-delivery/tests/download.rs`, `flow.rs`, `logging.rs`).
- The AI banner offers the download and the AI panel names the tier and the GPU (`tests/e2e/delivery.e2e.ts`); a page-level request to another origin is blocked (`tests/e2e/csp.e2e.ts`). The e2e does not run a download itself.

## Not proven yet

- **The Windows installer itself.** `tauri.conf.json` bundles with `targets: "all"`; this has not been built or installed in this effort. Building it makes Tauri fetch NSIS and WiX tooling, so it needs the DM's go-ahead.
- **A real download from the hosted `models-v1` release.** The opt-in test `crates/model-delivery/tests/real_release.rs` (`DM_REAL_DOWNLOAD=1`) installs the small tier (several GB). Not run.
- **Hardware.** The model spike and every benchmark ran on one machine: an NVIDIA RTX 5060 Laptop GPU with 8 GB. The large tier on larger cards, small-tier-only cards (4 to 6 GB), AMD and Intel GPUs on the Vulkan backend, and machines with no usable GPU are untested.
- **The engine fetch.** The llama.cpp engine is fetched only when the model folder has none; this path has been tested with fakes, not with a clean folder and the real release.

## Steps for a clean Windows machine (about an hour, mostly download time)

Record the date, the commit, the Windows version, the GPU and its free VRAM, and anything that failed with what you saw.

1. Install the built installer on a machine that has never had the app or `dm-world-ai`. Launch the app.
2. Open Settings, then the AI panel. Expected: it says models are missing and offers the download for the tier that fits this GPU.
3. Start the download. Expected: a progress bar; the files land in the model folder; no tier larger than half the free VRAM is fetched.
4. Cancel halfway, close the app, reopen, and start again. Expected: it resumes, not restarts.
5. After install, ask the lore assistant a question about a seeded World. Expected: an answer, with Vulkan or CUDA in use.
6. Turn the network off and use the AI. Expected: it still works (ADR 0006).
7. Repeat on a machine with no discrete GPU. Expected: the AI panel says AI is unavailable and the rest of the app works.
8. Damage one model file by hand and relaunch. Expected: the app notices and offers the download again.
