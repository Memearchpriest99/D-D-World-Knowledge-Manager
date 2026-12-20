# Clean-machine checklist (installer and model delivery)

What is proven by tests, and what only a person on a clean machine can prove. Rules: ADRs 0007, 0010, 0011, 0013. The full, tagged list of manual checks (including the items below that are still open) is [manual-checks.md](manual-checks.md); keep the "Not proven yet" list here in step with it.

## Proven by automated tests (run by `scripts/check.sh`)

- Tier choice: the largest tier that fits half the free VRAM, never above the hard cap; a tier fits exactly at its minimum free VRAM; less memory picks the small tier; no tier and no GPU install nothing; the GPU the DM chose decides (`crates/inference/tests/tiers.rs`, `install_tier.rs`).
- The tier file and the pinned asset manifest are validated: licences, sizes, checksums, footprints, every tier delivered (`crates/world-engine/tests/model_tiers.rs`, `crates/model-delivery/tests/manifest.rs`, `plan.rs`).
- Download: resume, checksum failure and retry, nothing installed until the checksum matches, logging (`crates/model-delivery/tests/download.rs`, `flow.rs`, `logging.rs`).
- The AI banner offers the download and the AI panel names the tier and the GPU (`tests/e2e/delivery.e2e.ts`); a page-level request to another origin is blocked (`tests/e2e/csp.e2e.ts`). The e2e does not run a download itself.

## Proven on the real release (opt-in, run by hand, 2026-12-18)

These ran against the hosted `models-v1` release with a fresh, empty model folder, on the code as merged with `post-v1-integration` (2026-12-18). Nothing was run in CI, and the DM's own model folder was not touched.

- **The small tier installs from the real release with matching checksums.** `crates/model-delivery/tests/real_release.rs` (`DM_REAL_DOWNLOAD=1`, with `DM_REAL_DOWNLOAD_DIR` to keep the folder): 28 files, 1,937,827,955 bytes planned. Every file was checked against its pinned sha256 and size, and the test asserts the plan is empty afterwards.
- **The engine is fetched on a folder that has none, and the sidecar then starts.** The same run planned and installed the 26 engine files (`bin/`, Vulkan) from the empty folder. `crates/inference/tests/real_sidecar.rs` (`DM_AI_REAL=1`, `DM_WORLD_AI_DIR` set to that folder) then started `llama-server` from it on the RTX 5060 Laptop GPU: the small tier loaded, its self-test passed, and it answered, streamed, cancelled and embedded. The Intel Arc 140T that the picker also lists loaded the small tier and passed its self-test; generation was not run on it.
- **Cancel and resume on the real download.** The first pass was cancelled with the same Cancel token the app uses, at 67 MB (9 s). The second pass planned again, resumed the part on disk (`model_part_resume`, from 44,547,925 bytes) and finished 1,915,260,192 bytes in 34 s. Both runs were on the merged `post-v1-integration` code. This was an in-process cancel, not a killed process; a killed process is not tested.

## Not proven yet

- **The Windows installer on a clean machine.** The installer builds (`npx tauri build`) and its contents are inspected (see below), but it has not been installed or run on a machine. Building makes Tauri fetch NSIS and WiX tooling, so it needs the DM's go-ahead.
- **Hardware.** The model spike and the benchmarks ran on one NVIDIA RTX 5060 Laptop GPU with 8 GB. The real release run also loaded the small tier on an Intel Arc 140T (load and self-test only). Untested: the large tier on larger cards (only the small tier was downloaded), small-tier-only cards (4 to 6 GB), AMD GPUs on the Vulkan backend, Intel Arc generation, and machines with no usable GPU.
- **The app's own download controls.** The real download was driven by the test, not through the AI panel or the banner, so the button, the progress bar and cancelling from the UI are still for a person (steps 2 to 4 below).
- **CUDA.** The CUDA set (llama.cpp b12900 CUDA 13.5 build, `bin/cuda/`, pinned in `data/ai/model-assets.json`: 31 files, 829,558,372 bytes) is not yet uploaded to the hosted release, so downloading it from there is not proven. It ran on the RTX 5060 Laptop GPU (driver 621.24, CUDA 13.5) from a local copy of the same files, checked against the pinned sha256: first start 21.6 s, second 10.6 s, self-test ok, reply generated, forced Vulkan also ok (ticket 20). Not proven: other NVIDIA GPUs and drivers (a driver that reports CUDA below 13.5, such as branch R580, falls back to Vulkan with a reason shown), a clean machine, the CUDA set downloaded from the hosted release, and ADR 0013 conditions 4 and 5 (the app's licence screen and user terms, and a reporting owner). The NVIDIA licence and Attachment B texts are pinned beside the runtime (`bin/cuda/LICENSE-NVIDIA-CUDA-EULA.txt`, `bin/cuda/LICENSE-NVIDIA-ATTACHMENT-B.txt`), but the app's licence screen does not show them yet.

## Opt-in: build the installer and inspect its contents

Not part of `scripts/check.sh`. Run it when the installer changes or before a release.

1. Build (needs the DM's go-ahead the first time: Tauri downloads NSIS and WiX tooling; NSIS is then cached):
   `npx tauri build` from the repo root, with `CARGO_TARGET_DIR` set as usual. It writes
   `target/release/bundle/nsis/DM World Knowledge Graph_<version>_x64-setup.exe` (and an `.msi` under `bundle/msi`).
2. Inspect the NSIS installer: `npm run inspect:installer -- "<path to the -setup.exe>"`. It lists every entry with its size, using 7-Zip's listing (`7z l -slt`), and extracts or runs nothing. It fails (exit 1) when a required entry is missing or empty. The required entries are `REQUIRED_ENTRIES` in `scripts/lib/installer-contents.mjs`: the app executable, the Apache-2.0 `LICENSE` text, and the font notices (`licences/THIRD-PARTY-NOTICES.txt`), the SIL OFL 1.1 text (`licences/OFL-1.1.txt`) and the CC BY-SA 4.0 legal text (`licences/CC-BY-SA-4.0-legalcode.txt`). All of them are added to the bundle through `bundle.resources` in `src-tauri/tauri.conf.json`. 7-Zip is found from `SEVEN_ZIP`, then `C:/Program Files/7-Zip/7z.exe`, then PATH.
3. The `.msi` cannot be listed by 7-Zip (it shows one entry), so the script refuses it with exit 2. A folder can be inspected too, but the NSIS staging folder (`target/release/nsis/x64`) holds only the installer scripts and the payload is inside the `.exe`, so inspect the `.exe`.
4. Tests for the helpers: `npm run test:installer` (pure, no build needed).

Do not install or run the built installer for this check. Installing it is step 1 of the clean-machine steps below.

Findings from the first inspection (2026-12-18): the first NSIS build held only `dm-world-app.exe` and the uninstaller; the Apache-2.0 `LICENSE` text was missing and is now bundled. The fonts' licence texts (OFL and CC BY-SA, see `docs/third-party-fonts.md`) were not in the installer. Now bundled: the second build (2026-12-18, `DM World Knowledge Graph_0.1.0_x64-setup.exe`, 4.13 MiB) lists all three font licence files, and `npm run inspect:installer` passes with five required entries. The CC BY-SA text in the installer is byte-identical to the copy fetched from the official source that day.

## Steps for a clean Windows machine (about an hour, mostly download time)

Record the date, the commit, the Windows version, the GPU and its free VRAM, and anything that failed with what you saw.

1. Install the built installer on a machine that has never had the app or `dm-world-ai`. Launch the app.
2. Open Settings, then the AI panel. Expected: it says models are missing and offers the download for the tier that fits this GPU.
3. Start the download. Expected: a progress bar; the files land in the model folder; no tier larger than half the free VRAM is fetched. (The download itself is proven by the real-release test; this step checks the UI.)
4. Cancel halfway, close the app, reopen, and start again. Expected: it resumes, not restarts. (Cancel and resume in the download code are proven by the real-release test; the button and the restart after closing the app are not.)
5. After install, ask the lore assistant a question about a seeded World. Expected: an answer. On an NVIDIA GPU the app chooses CUDA and the AI panel says so, with the CUDA set listed in the delivery plan before anything is fetched (about 830 MB of files, on top of the models); the log's `ai_backend` event names the same backend. Other GPUs use Vulkan, which the panel also names.
6. Turn the network off and use the AI. Expected: it still works (ADR 0006).
7. Repeat on a machine with no discrete GPU. Expected: the AI panel says AI is unavailable and the rest of the app works.
8. Damage one model file by hand and relaunch. Expected: the app notices and offers the download again.
