# Model tier spike (Phase 3 ticket 02)

Findings from benchmarking the candidate models on the DM's machine, and the schema of the tier data file that ticket 03 reads. The data file is `data/ai/model-tiers.json`; the rule that uses it is ADR 0010.

## Status

- Tiers: **small** (Qwen3.5 2B, Q4_K_M) and **large** (Qwen3.5 4B, Q4_K_M). Both use one embedding model, Qwen3-Embedding-0.6B Q5_K_M.
- Two backends are measured per tier, Vulkan and CUDA (ticket 10, 2026-12-18). Each backend has its own footprints and tiers in the data file; the budget uses the chosen backend's set. The CUDA figures are measured, not copies of Vulkan's.
- The CUDA build is llama.cpp b12900 CUDA 13.5 (the pin since ticket 20; the 12.4 build it replaced is kept for comparison). See "CUDA against Vulkan" below for the speed, the cold start and the verdict for ticket 11.
- Qwen3.5 0.8B was measured and rejected (6 of 13 eval items; see below). It stays in the data file as a candidate, referenced by no tier.
- The eval is opt-in and local: `DM_MODEL_SPIKE=1 npm run model-spike -- --khazan <path>`. It is never run by `scripts/check.sh` or CI.

## Machine and toolchain

- GPU: NVIDIA GeForce RTX 5060 Laptop GPU, 8151 MiB total, driver 621.24. About 7.1 GB was free when the models loaded.
- llama.cpp: release **b12900** (build commit 441d04598), Windows x64 Vulkan build `llama-b12900-bin-win-vulkan-x64.zip` (sha256 `7434b12aca65439475cf5c91d7cc48d08c3e4ee13ca804aaab0dc21aae9e4585`, the digest published on the GitHub release).
- Installed at `C:/Users/guych/dm-world-ai/bin/llama-b12900-win-vulkan-x64/`. It contains `llama-server.exe`, `llama-bench.exe`, `llama-completion.exe`, `llama-quantize.exe` and the Vulkan backend. Its `llama-embedding` tool is not in this zip; the runner uses `llama-server` for embeddings.
- Models are in `C:/Users/guych/dm-world-ai/models/`. Checksums for the zip and every model are in `C:/Users/guych/dm-world-ai/SHA256SUMS`. Outside the repo, as the DM asked.

### CUDA and Vulkan builds (ticket 10)

- GPU and driver: the same RTX 5060 Laptop GPU (compute capability 12.0, 8151 MiB), driver 621.24, which reports CUDA 13.5 to applications.
- Vulkan: `llama-b12900-bin-win-vulkan-x64.zip`, sha256 `7434b12a…`, the GitHub release digest.
- CUDA 12.4 (replaced by 13.5 in ticket 20): `llama-b12900-bin-win-cuda-12.4-x64.zip` (sha256 `2425c09f…`) and `cudart-llama-bin-win-cuda-12.4-x64.zip` (sha256 `8c79a9b2…`).
- CUDA 13.5 (the shipped pin, ticket 20): `llama-b12900-bin-win-cuda-13.5-x64.zip` (sha256 `e7544eb7…`, 234,064,479 bytes) and `cudart-llama-bin-win-cuda-13.5-x64.zip` (sha256 `c2bf4cc2…`, 426,314,199 bytes).
- Every archive was checked against its GitHub digest and extracted into a scratch folder outside the repo. Models were fetched fresh from the pinned `models-v1` release and checked against the manifest. Nothing was written to the DM's model folder or to the app's data folder. The Khazan eval World was copied read-only from app data into scratch. The driver's default JIT cache (`%APPDATA%\NVIDIA\ComputeCache`) was written by the spike runs, since they used the default cache path.

## Candidate models

Licences were read from each GGUF file's `general.license` metadata during the run, and every file is Apache-2.0. The sha256 values match the Hugging Face LFS hashes of the source repositories.

| Id | File | Source | Licence | sha256 |
| --- | --- | --- | --- | --- |
| `qwen3.5-0.8b-q4_k_m` | Qwen_Qwen3.5-0.8B-Q4_K_M.gguf | bartowski/Qwen_Qwen3.5-0.8B-GGUF | Apache-2.0 | `fb044e93939a70469c905781334f5de1e6c8b608ced6cbc8c9249bd4127d9526` |
| `qwen3.5-2b-q4_k_m` | Qwen_Qwen3.5-2B-Q4_K_M.gguf | bartowski/Qwen_Qwen3.5-2B-GGUF | Apache-2.0 | `57a1085840f497d764a7fc5d346922dbde961efb54cc792ea81d694fd846a1d8` |
| `qwen3.5-4b-q4_k_m` | Qwen_Qwen3.5-4B-Q4_K_M.gguf | bartowski/Qwen_Qwen3.5-4B-GGUF | Apache-2.0 | `13c16f426047e2de38cd075bdade4a7bcbc8c774384876f677740cda65f8a983` |
| `qwen3-embedding-0.6b-f16` | Qwen3-Embedding-0.6B-f16.gguf | Qwen/Qwen3-Embedding-0.6B-GGUF | Apache-2.0 | `421a27e58d165478cc7acb984a688c2aa41404968b0203e7cd743ece44c54340` |
| `qwen3-embedding-0.6b-q8_0` | Qwen3-Embedding-0.6B-Q8_0.gguf | Qwen/Qwen3-Embedding-0.6B-GGUF | Apache-2.0 | `06507c7b42688469c4e7298b0a1e16deff06caf291cf0a5b278c308249c3e439` |
| `qwen3-embedding-0.6b-q5_k_m` | Qwen3-Embedding-0.6B-Q5_K_M.gguf | requantised locally from the official f16 with `llama-quantize` (b12900) | Apache-2.0 | `86547133f826af4a2649bb4ca4793b5d0bb49fa1b5726df3b396007755d4afb6` |

## Measured footprints

Measured at the generation context of 4096 tokens and the embedding context of 512 tokens. The GPU total is weights plus KV (and recurrent state) plus the compute buffer, from llama.cpp's allocation log. The nvidia-smi column is the change in device memory used by the process, as a cross-check. Host is the host-side token table and is not budgeted.

Ticket 10 re-measured the Vulkan figures on 2026-12-18 with the same harness: the three tier models match the table below to the byte. The CUDA 12.4 figures for the same three models are next to them.

| Backend | Id | Weights MiB | KV MiB | Compute MiB | GPU total MiB | Host MiB | nvidia-smi MiB | Overhead MiB |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| Vulkan | `qwen3.5-2b-q4_k_m` | 1259.4 | 67.3 | 30.0 | **1356.7** | 397.9 | 1378 | 21 |
| Vulkan | `qwen3.5-4b-q4_k_m` | 2740.8 | 178.2 | 39.0 | **2958.0** | 497.3 | 2980 | 22 |
| Vulkan | `qwen3-embedding-0.6b-q5_k_m` | 417.9 | 56.0 | 22.5 | **496.5** | 121.5 | 515 | 19 |
| CUDA 12.4 | `qwen3.5-2b-q4_k_m` | 1259.4 | 67.3 | 28.0 | **1354.7** | 397.9 | 1463 | 108 |
| CUDA 12.4 | `qwen3.5-4b-q4_k_m` | 2740.8 | 178.2 | 39.0 | **2958.0** | 497.3 | 3069 | 111 |
| CUDA 12.4 | `qwen3-embedding-0.6b-q5_k_m` | 417.9 | 56.0 | 26.5 | **500.5** | 121.5 | 607 | 107 |

Overhead is nvidia-smi minus the GPU total: the CUDA context and runtime that a CUDA process holds, which llama.cpp's device breakdown does not count. The sidecar runs two server processes (embedding and generation), so about 215 MiB of CUDA overhead is in device memory and in no footprint. The 50% budget has room for it, but the figure is recorded here, not budgeted.

The CUDA set has the three tier models only. The rejected 0.8B model and the two other embedding quantisations (Q8_0, f16) are Vulkan-only, as they were before.

| Id | File | Weights MiB | KV MiB | Compute MiB | GPU total MiB | Host MiB | nvidia-smi MiB | Context |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `qwen3.5-0.8b-q4_k_m` | Qwen_Qwen3.5-0.8B-Q4_K_M.gguf | 521.6 | 67.3 | 21.0 | **609.9** | 198.9 | 631 | 4096 |
| `qwen3.5-2b-q4_k_m` | Qwen_Qwen3.5-2B-Q4_K_M.gguf | 1259.4 | 67.3 | 30.0 | **1356.7** | 397.9 | 1378 | 4096 |
| `qwen3.5-4b-q4_k_m` | Qwen_Qwen3.5-4B-Q4_K_M.gguf | 2740.8 | 178.3 | 39.0 | **2958.0** | 497.3 | 2980 | 4096 |
| `qwen3-embedding-0.6b-f16` | Qwen3-Embedding-0.6B-f16.gguf | 1136.5 | 56.0 | 22.5 | **1215.0** | 296.2 | 1232 | 512 |
| `qwen3-embedding-0.6b-q8_0` | Qwen3-Embedding-0.6B-Q8_0.gguf | 603.9 | 56.0 | 22.5 | **682.4** | 157.4 | 701 | 512 |
| `qwen3-embedding-0.6b-q5_k_m` | Qwen3-Embedding-0.6B-Q5_K_M.gguf | 417.9 | 56.0 | 22.5 | **496.5** | 121.5 | 515 | 512 |

Generation models were loaded with `--fit off -ngl 99 -b 512 -ub 256 -np 1`; embedding models with `--embeddings --pooling last -b 2048 -ub 512 -np 1`. The compute buffer depends on these batch sizes, so the app must load with the same ones for the numbers to hold.

**Context length.** The 4B model at 8192 tokens needs 3088 MiB, which with the Q5_K_M embedding model (496 MiB) is 3584 MiB. That is just over 50% of the 7131 MiB free on this card (3565 MiB). At 4096 tokens it is 2958 MiB and fits. So every tier uses 4096 tokens. The 8192-token figures are kept in `results-ctx8192.json`.

## Tier footprints and the budget

| Backend | Tier | Generation | Embedding | Footprint | Free VRAM needed (50% rule) |
| --- | --- | --- | --- | --- | --- |
| Vulkan | small | Qwen3.5 2B Q4_K_M | Q5_K_M | 1853.1 MiB (1,943,158,129 B) | 3706.2 MiB (3,886,316,258 B) |
| Vulkan | large | Qwen3.5 4B Q4_K_M | Q5_K_M | 3454.5 MiB (3,622,274,335 B) | 6909.0 MiB (7,244,548,670 B) |
| CUDA 12.4 | small | Qwen3.5 2B Q4_K_M | Q5_K_M | 1855.1 MiB (1,945,255,281 B) | 3710.3 MiB (3,890,510,562 B) |
| CUDA 12.4 | large | Qwen3.5 4B Q4_K_M | Q5_K_M | 3458.5 MiB (3,626,468,639 B) | 6916.9 MiB (7,252,937,278 B) |

The hard cap is 4 GiB on both backends. Both backends' large tiers are within it.

The hard cap is 4 GiB (4,294,967,296 B). The smallest tier is 1853 MiB, so the budget rule needs at least 3706 MiB of free device-local VRAM. An Intel UHD with 1.8 GB free gets a budget of about 900 MiB, which fits neither tier (and not the rejected 0.8B tier either, at about 1106 MiB). That device falls back to rule-based mode, as the spec expects.

## CUDA against Vulkan (ticket 10)

Measured 2026-12-18 on the RTX 5060 Laptop GPU, driver 621.24, with the builds above. Three sets of numbers:

- **Campaign.** Two passes (A and B) of the whole spike per backend: `scripts/model-spike/run.mjs --speed`, which runs llama-bench for 512 prompt tokens and 128 generated tokens with 5 repetitions, and times a 24-text embedding batch 5 times. The table is the median of the 10 samples across both passes. Other agents were building on this machine, and the CPU load at each run ranged from 1% to 63% (recorded in each results file), so these are loaded-machine numbers.
- **Quiet repeats.** Two llama-bench passes per tier model (5 repetitions each), and three embedding runs (single text, 24 texts and 96 texts, 5 requests each). Sampled at the end of each set, the CPU load was 22% to 34%. These are the cleaner numbers.
- **Cold start.** The sidecar's sequence: embedding server, generation server, then a self-test. Both cold runs used an empty `CUDA_CACHE_PATH`.

### Speed, campaign (loaded machine)

| Backend | Tier model | Prompt tok/s | Generation tok/s | Embedding batch of 24 (ms) |
| --- | --- | --- | --- | --- |
| Vulkan | 2B Q4_K_M | 7416 | 134.4 | |
| CUDA 12.4 | 2B Q4_K_M | 7360 | 146.1 | |
| CUDA 13.5 | 2B Q4_K_M | 7403 | 136.8 | |
| Vulkan | 4B Q4_K_M | 2586 | 64.8 | |
| CUDA 12.4 | 4B Q4_K_M | 2575 | 69.7 | |
| CUDA 13.5 | 4B Q4_K_M | 2828 | 73.6 | |
| Vulkan | Embedding Q5_K_M | | | 202.2 |
| CUDA 12.4 | Embedding Q5_K_M | | | 286.7 |
| CUDA 13.5 | Embedding Q5_K_M | | | 319.0 |

Per-pass medians (pass A, pass B): Vulkan 2B tg 136.5 and 133.8; CUDA 12.4 2B tg 138.7 and 150.6; CUDA 13.5 2B tg 135.6 and 148.8. Vulkan embedding 204.6 and 179.1 ms; CUDA 12.4 292.7 and 276.4 ms; CUDA 13.5 299.0 and 319.4 ms. Individual generation samples ranged from 91 to 161 tok/s on the 2B tier and from 57 to 77 tok/s on the 4B tier, which is the loaded machine.

### Speed, quiet repeats

| Backend | 2B prompt tok/s | 2B generation tok/s | 4B prompt tok/s | 4B generation tok/s | Embedding, one text (ms) | Embedding, 24 texts (ms) | Embedding, 96 texts (ms) |
| --- | --- | --- | --- | --- | --- | --- | --- |
| Vulkan | 5957 | 128.1 | 2552 | 60.4 | 16.2 | 226.8 | 750.9 |
| CUDA 12.4 | 6057 | 138.6 | 2444 | 62.6 | 15.7 | 181.8 | 591.8 |
| CUDA 13.5 | 6315 | 125.8 | 2504 | 68.2 | 16.3 | 173.3 | 590.9 |

The quiet medians are over 10 generation samples and 15 (24 texts) or 9 (96 texts) embedding samples. The generation spread is wide (2B generation 75 to 146 tok/s, 4B 50 to 73 tok/s), so treat differences under about 10% as noise.

What the two sets say together:

- Prompt processing is level across backends on both tiers: every comparison is within about 10%, and the spread between passes is of the same size.
- Generation is between 2% slower and 14% faster on CUDA. The 2B tier ranges from 2% slower (CUDA 13.5, quiet) to 9% faster (CUDA 12.4). The 4B tier shows the clearest gain, 4 to 14%.
- The embedding batch depends on how busy the machine is. On a quiet machine CUDA is about 20% faster for 24 and 96 texts, with single requests level at about 16 ms. In the loaded campaign CUDA was 40 to 60% slower. The loaded result is the one that flipped, so the sign of the embedding gap follows host load, not the backend alone.

### Cold start (CUDA 12.4 against 13.5)

| Build | Run | Embedding server healthy | Generation server healthy | First self-test | Total | Driver cache written |
| --- | --- | --- | --- | --- | --- | --- |
| CUDA 12.4 | cold, run 1 | 47.7 s | 45.3 s | 29.7 s | **122.8 s** | 49.5 MB (26 files) |
| CUDA 12.4 | cold, run 2 | 47.7 s | 47.4 s | 29.6 s | **124.7 s** | 49.5 MB (26 files) |
| CUDA 12.4 | warm | 1.6 s | 2.6 s | 0.3 s | **4.6 s** | none new |
| CUDA 13.5 | cold, run 1 | 1.9 s | 2.1 s | 0.4 s | **4.4 s** | 3 KB (3 files) |
| CUDA 13.5 | cold, run 2 | 1.3 s | 2.4 s | 0.3 s | **4.1 s** | 3 KB (3 files) |
| CUDA 13.5 | warm | 1.3 s | 2.1 s | 0.3 s | **3.7 s** | none new |

Cause, measured. The CUDA 12.4 build reports `CUDA : ARCHS = 500,610,700,750,800,860,890,900` at start. Its `ggml-cuda.dll` holds native code only for sm_86 and sm_89, and PTX for sm_50 to sm_90. The RTX 5060 is sm_120, so the driver compiles the kernels from PTX on first use and caches the result. The cache is in `CUDA_CACHE_PATH`, which defaults to `%APPDATA%\NVIDIA\ComputeCache`. A cold start writes about 49.5 MB of that cache, and the cold time is almost all of it. The CUDA 13.5 build reports `ARCHS = 750,800,860,890,900,1030,1200,1210`, which lists sm_120 and sm_121 among its compiled architectures. Its cold start compiles nothing, as the 3 KB cache shows.

Ticket 09 saw 202 s for a first start and 6 s for a second. Here the first start took about 123 s. The difference is not explained: the model files were in the Windows file cache during these runs, so a cold disk cache is not part of these numbers. The OS file cache was not flushed.

The JIT cache on this machine's default path was already 823 MB, from earlier runs of several builds. The app's first CUDA start on a machine that has never run CUDA would pay the cold cost on the 12.4 build.

### Verdict for ticket 11

**A runtime benchmark is justified, by the ticket's own rule (close or mixed).** CUDA does not win by a wide margin on every tier:

- Prompt processing is level on both tiers (within about 10%).
- Generation is between 2% slower and 14% faster on CUDA, with the 4B tier showing the clearest gain.
- The 24-text embedding batch is about 20% faster on CUDA on a quiet machine (173 to 182 ms against 227 ms) and 40 to 60% slower on a loaded one (287 to 319 ms against 202 ms).

Consequence for ticket 11: its benchmark has to include the embedding batch, be run under the real load it will meet, and use a margin wider than the largest generation gap (about 15%). The rule's pick of CUDA is never badly wrong on generation, so the stakes are modest. The DM may still choose to close ticket 11 as not worth it.

### 13.x build: is it clearly better?

Yes on start, neutral on speed. It removes the cold start (122.8 s to 4.4 s), needs no driver cache (3 KB against 49.5 MB), and has native sm_120 code. Its speed is within the noise of the 12.4 build (campaign and quiet numbers above). Its runtime set is also smaller: the same file list as the pinned 12.4 set is 829,481,581 bytes against 1,431,688,531 bytes (the 13.5 zip has no `LICENSE` file, 1,078 bytes, so that file is not counted). The difference is mostly `ggml-cuda.dll` (224,927,232 bytes against 807,860,736) and `cublas64_13.dll` (55 MB against 100 MB); `cublasLt64_13.dll` is larger (499 MB against 474 MB).

Switching the pin would take: new manifest entries for the 13.5 llama zip (sha256 `e7544eb7…`) and cudart zip (sha256 `c2bf4cc2…`); the 13.5 `cudart64_13.dll`, `cublas64_13.dll` and `cublasLt64_13.dll` in place of the `_12` names; the NVIDIA licence and the ADR 0013 notices for the 13.x runtime; the `cudaVersion` in the tier file to `13.5`; and a hosting upload, as for 12.4. The cost is a CUDA 13.5 driver requirement, so NVIDIA machines with an older driver would fall back to Vulkan. That minimum driver was not checked here. **The shipped pin is unchanged. This is a report for the DM's decision.**


The eval (`scripts/model-spike/eval-set.json`) has 13 items: 7 lore questions answered from a context (2 must refuse with "I don't have that in your world"), 3 predicate proposals, and 3 structured Node proposals. Output for predicate and structured items is constrained with a JSON schema, as the app will do. Times are from llama.cpp's own timings, measured on short prompts; they are not long-context numbers.

| Model | Passed | Mean prompt time | Mean generation (tok/s) |
| --- | --- | --- | --- |
| `qwen3.5-0.8b-q4_k_m` | 6/13 | 106 ms | 139.7 |
| `qwen3.5-2b-q4_k_m` | 13/13 | 136 ms | 88.1 |
| `qwen3.5-4b-q4_k_m` | 13/13 | 196 ms | 56.0 |

The 0.8B model failed the lore questions for Harasia, Ishela and Harbour Reach, answered the refusal questions with "my world" instead of "your world", proposed "pays tithe to" for a fealty note, and typed a fishing village as a "Session Log". Both 2B and 4B passed everything. Thirteen items is a small sample: one item is 7.7 points.

## Embedding recall on Khazan and a distractor set

Fifteen queries over 24 nodes: the 8 Khazan nodes (6 edges, no hooks, no secrets) and 16 synthetic nodes. The synthetic nodes include five taverns sharing one template, two of them titled "The Gilded Lantern", and templated NPC hooks. Recall at k is averaged over queries, with the query prefixed as Qwen3-Embedding expects. Dimensions below 1024 are the leading components of the vector, re-normalised.

| Dimensions | f16 (recall @1 / @3 / @5) | Q8_0 | Q5_K_M (chosen) |
| --- | --- | --- | --- |
| 1024 | 0.833 / 0.867 / 0.933 | 0.833 / 0.867 / 0.933 | 0.833 / 0.867 / 1.000 |
| 512 | 0.900 / 0.933 / 0.933 | 0.900 / 0.933 / 0.933 | 0.833 / 0.933 / 0.933 |
| 256 | 0.833 / 0.933 / 0.933 | 0.833 / 0.933 / 0.933 | 0.833 / 0.933 / 0.933 |
| 128 | 0.833 / 0.933 / 0.933 | 0.833 / 0.933 / 0.933 | 0.833 / 0.933 / 0.933 |

Q5_K_M at 1024 dimensions has the best recall@5 (1.0). The two embedding errors each model made were the same:

- "Who in Harbour Reach owes money to the Thieves' Guild?" ranks k:2 first (gold s-p1); "Which realm lies inside Khazan?" ranks k:6 first (gold k:7). The Khazan "Thieves' Guild" node is a near-neighbour of its member. Recall is still full at @5 for Q5.
- The near-duplicate taverns are separated correctly by their hooks: "smuggled Verdant wine" finds The Gilded Lantern in Harbour Reach, and "ghost-story nights" finds the one in Stonemere, though they share a title.
- Khazan's two nodes titled "Mordin" have identical public text, so no embedding can rank one above the other. Ticket 03 should not expect a fix from the model.

Recommendation: keep 1024 dimensions (ADR 0012) with Q5_K_M. The truncated vectors cost recall@5 on this set (0.933 at 512 and 128), but the set has 15 queries, so a difference of one query is the whole result. Storage at 1024 is about 4 KB per vector.

## Tier data file schema (`data/ai/model-tiers.json`)

Read by `world_engine::parse_model_tiers`, which returns `ModelTiers` or `TierFileError`. Errors are `Invalid { rule, detail }`, where `rule` is one of the names below. Schema version 2 (ticket 07) moved tiers and measurements under a backend; the footprints are the same numbers as before.

- Top level: `schemaVersion` (2), `budgetPercent` (50), `hardCapBytes` (4294967296), `models`, `backends`, plus `note` for information.
- `models[]` (shared by every backend): `id`, `role` (`generation` or `embedding`), `family`, `parameters`, `quantisation`, `file`, `sizeBytes`, `sha256`, `licence`, `source`, `dimensions` (embedding), `contextLength`, `evaluation`, `note`.
- `backends[]`: `id` (the backend's name, such as `vulkan`), `label`, `serverDevice` (the `--device` the server is given, `Vulkan0`), `visibleDevicesEnv` (the variable that restricts the server to the chosen GPU, `GGML_VK_VISIBLE_DEVICES`), `measuredWith` (the load parameters the numbers were measured with, for information), `measured` (by model id: `weightsBytes`, `kvBytes`, `computeBytes`, `footprintBytes`, `hostBytes`), and `tiers` (smallest first).
- `backends[].tiers[]`: `id`, `label`, `generation`, `embedding`, `contextLength`, `footprintBytes`, `minFreeVramBytes`.

A new backend (CUDA, for example) is a new entry in `backends` with its own measurements and tiers, plus its engine files in the asset manifest tagged with its id, plus a GPU probe in the inference crate (`crates/inference/src/sidecar/probe.rs`).

Rules and their names:

| Rule | Checks |
| --- | --- |
| `schema-version` | version is 2 |
| `budget` | budgetPercent in 1..=100; each tier's minFreeVramBytes × budgetPercent covers its footprint × 100 |
| `duplicate-model`, `duplicate-backend`, `duplicate-tier` | ids are unique (tiers within their backend) |
| `backends` | at least one backend; each backend has at least one tier (`tiers`) |
| `role` | models are generation or embedding; tiers use each in the right role |
| `licence` | every model, including rejected candidates, is Apache-2.0 or MIT |
| `checksum` | sha256 is 64 hex characters |
| `measured-footprint` | a backend's weights + KV + compute equals the model's footprint |
| `unknown-model` | every tier reference and every measurement resolves to a model |
| `unmeasured-model` | every model a backend's tier uses has a measurement on that backend |
| `context` | tier contextLength equals its generation model's |
| `one-embedding-model` | every tier of every backend uses the same embedding model |
| `footprint-sum` | a tier's footprint equals the generation plus embedding measurements of its backend |
| `hard-cap` | tier footprint is within hardCapBytes |

The asset manifest (`data/ai/model-assets.json`, schema 2) tags every `bin/` engine file with its backend id (`backend`); model files carry none. Its rules are in `crates/model-delivery/src/manifest.rs`: an engine file names a backend the tier file lists, and every backend has a `llama-server` in the manifest.

Ticket 03 picks the largest tier whose `minFreeVramBytes` is met by the chosen device's free VRAM at load, and whose footprint is also within the hard cap. The supervisor reads the tiers of the backend in use.

## Other programs' GPU memory on WDDM (ticket 31, 2026-12-18)

Checked on the RTX 5060 Laptop GPU (driver 621.24, WDDM) with a one-off NVML probe kept outside the repo, and with `nvidia-smi -q`:

- `nvmlDeviceGetMemoryInfo` reports total, free and used device memory, and matches nvidia-smi (8151 MiB total).
- `nvmlDeviceGetComputeRunningProcesses_v3` and `nvmlDeviceGetGraphicsRunningProcesses_v3` list processes (7 and 7 entries at the time, the same programs in both lists), but every entry's `usedGpuMemory` is NVML's "not available" value (u64 max). nvidia-smi shows `[N/A]` and reads "Not available in WDDM driver model".

So per-process memory is not reported on this machine, and the app does not read it. The AI panel's other-programs figure is the device's used memory less this app's own use. Before a load this app holds no model memory, so the figure is the whole used memory. It is shown when other programs changed the tier, or hold more than a quarter of the device, as "About N GB of this GPU is in use by other programs" (with ", so a smaller model is used" when the tier changed). The notice carries a byte total and a flag only, never a process name, path or id (ADR 0021). It exists only where NVML reads the GPU, which is the CUDA backend; the Vulkan backend has no such reading.

Consequence: WebView2's GPU memory is counted as other programs, because the app cannot tell it apart without per-process figures.

## Judgement calls and gaps

- **Tiers are 2B and 4B.** The 0.8B model is measured and rejected on quality, not on size. It needs 1106 MiB with the shared embedding model, which would have served a GPU with 2.2 GB free.
- **Embedding context 512.** Public node text is a title, labels, a hook of at most 200 characters, and traits, so it stays well under 512 tokens. Ticket 03 should enforce this when it writes vectors. The earlier 2048-token run cost 224 MiB of KV for no change in recall.
- **Khazan is sparse.** The eval adds synthetic distractors, which is why the near-duplicate tests are real even though the test World's own content is thin.
- **Not measured.** Long-context prompt speed (a full retrieval context, or the onboarding harness summary), a second GPU (the Intel UHD), and a Vulkan memory-budget reading during a live load. Ticket 03 should check the budget with the real load path.
- **The eval is not a quality bar.** It is 13 generation items and 15 retrieval queries on one machine.
- **Q5_K_M is our own quantisation** of Qwen's official f16, produced with llama.cpp b12900. Its licence is the source's, Apache-2.0.
- **No llama-embedding binary** was needed; the runner uses `llama-server` for both models.

### Ticket 10 judgement calls

- **`measured_bytes` read 0 on CUDA: a limit of `cuMemGetInfo`, replaced by NVML (ticket 25).** The sidecar's post-load reading was the drop in `cuMemGetInfo` free memory across the load. A standalone probe (ticket 10) read free memory at 7043 MiB before, during and after a 2B load, while nvidia-smi went from 806 to 2269 MiB, and the driver's figure did not move when another process allocated 1463 MiB. The reading was therefore 0 by construction on this WDDM machine, and the same figure set the budget's free memory. Ticket 25 reads free and used memory from NVML (`nvml.dll` from the user's driver in System32, matched to the GPU by UUID) for the CUDA budget and the post-load measurement. Without NVML the driver's and Vulkan's readings stand, and the AI panel's CUDA row says so. Checked on this machine (2026-12-18, opt-in `real_cuda` test): NVML 7211 MiB free, nvidia-smi 7212 MiB. The Vulkan probe uses `VK_EXT_memory_budget` and was not tested this way.
- **CUDA context overhead** (about 108 MiB per CUDA process, see the table above) is not budgeted. The 50% rule has room for two processes, but this is a decision for the DM.
- **Build choice.** Ticket 10 did not switch the pin; ticket 20 did, to 13.5 (see "CUDA 13.5 pin" at the end).
- **CUDA set measured on three models only.** The validator needs a measurement only for the models a tier uses.
- **Embedding gap is load-dependent.** Quoting the quiet and loaded numbers separately is deliberate: one set alone would give the wrong sign.


```
DM_MODEL_SPIKE=1 npm run model-spike -- --khazan "$APPDATA/app.dmworld.knowledgegraph/worlds/Khazan.world.bak"
```

Copy Khazan.world before running and point `--khazan` at the copy. The runner opens it read only. It writes results to `C:/Users/guych/dm-world-ai/spike/results.json` and per-model server logs to `.../spike/logs/`. Options: `--device`, `--gen`, `--emb`, `--ctx`, `--embctx`, `--bin`, `--models`, `--out`.

### Per backend (ticket 10)

```
DM_MODEL_SPIKE=1 node scripts/model-spike/run.mjs --backend cuda --bin <llama-b12900 CUDA dir> --models <gguf dir> --khazan <Khazan copy> --out <results.json> --ctx 4096 --embctx 512 --gen qwen3.5-2b-q4_k_m,qwen3.5-4b-q4_k_m --emb qwen3-embedding-0.6b-q5_k_m --speed
```

`--backend vulkan` runs the Vulkan build on `Vulkan1`. `--speed` adds the llama-bench and embedding batch timings. Cold start: set `CUDA_CACHE_PATH` to an empty folder and start the embedding and generation servers in the sidecar's order.

## CUDA 13.5 pin (ticket 20, 2026-12-18)

Machine: the same RTX 5060 Laptop GPU, driver 621.24 (reports CUDA 13.5), llama.cpp b12900 (commit 441d04598). Builds: `llama-b12900-bin-win-cuda-13.5-x64.zip` (sha256 `e7544eb7…`, 234,064,479 bytes) and `cudart-llama-bin-win-cuda-13.5-x64.zip` (sha256 `c2bf4cc2…`, 426,314,199 bytes), both equal to GitHub's published digests, extracted to a scratch folder. The pinned set is 31 files under `bin/cuda/`, 829,558,372 bytes raw (the 12.4 set was 1,431,688,531). The zip has no MIT `LICENSE`: that file is upstream b12900's, sha256 `94f29bbe…`, the same as the Vulkan pin. `llama-connect.exe` and the other tools are not pinned; `nvcuda.dll` is never shipped.

Footprints at the tier contexts (`--ctx 4096 --embctx 512`), device-local bytes:

| Model | Weights | KV | Compute | GPU total | Host | nvidia-smi delta (MiB) |
|---|---|---|---|---|---|---|
| Qwen3.5 2B Q4_K_M | 1,320,576,614 | 70,537,708 | 29,370,614 | **1,420,484,936** | 417,175,962 | 1411 |
| Qwen3.5 4B Q4_K_M | 2,873,884,672 | 186,908,672 | 40,904,950 | **3,101,698,294** | 521,467,331 | 3128 |
| Qwen3-Embedding 0.6B Q5_K_M | 438,241,853 | 58,720,256 | 27,808,236 | **524,770,345** | 127,401,984 | 683 |

These equal the 12.4 figures to the byte, so the tier data keeps its CUDA footprints (small 1,945,255,281 B, large 3,626,468,639 B) and only the `cudaVersion` and build names change. Quality on 13.5: 2B 13 of 13, 4B 13 of 13, embedding recall@5 at 1024 = 1.

Speed, 5 runs each, at the tier contexts. The host was not quiet (CPU load 33 to 51 percent during these runs, as printed in the results file):

- 2B: prompt 5,978 tok/s; generation median 91.1 tok/s (samples 71.0 to 121.7).
- 4B: prompt 2,537 tok/s; generation median 69.6 tok/s (45.6 to 71.7).
- Embedding batch of 24 texts: median 339 ms (329 to 342).

An earlier run at the default 8192 context, kept for comparison and not used for footprints: 2B generation median 129.5 tok/s (79.6 to 147.3, CPU load 40 to 54 percent), 4B 53.3 tok/s (52.0 to 54.1, CPU 79 to 90 percent), embedding 289 ms (281 to 301, CPU 88 to 73 percent). Host load moves these by tens of percent. Ticket 10's quiet 13.5 figures (2B 125.8, 4B 68.2 tok/s) remain the quiet reference.

Real run, from a fresh scratch folder (not the DM's `dm-world-ai` or app data), with `real_sidecar` and the shipped tier file:

- CUDA: `ai_backend` chose `cuda`. Start 21.6 s on the first run (4B load 12.7 s, embedding load 4.3 s) and 10.6 s on the second. First self-test ok in 367 ms. The reply to a short question was generated on the large tier (4B) at 57.6 tok/s, and the log agrees. `measured_bytes` read 0 on CUDA, the limit from ticket 10; ticket 25 replaced that reading with NVML.
- Forced Vulkan (`DM_AI_BACKEND_OVERRIDE=vulkan`): `ai_backend` chose `vulkan`, start 38.4 s, self-test ok in 282 ms, reply generated.

Minimum driver: CUDA 13.5 belongs to driver branch R620 (NVIDIA CUDA Toolkit release notes, Table 2, "CUDA Toolkit and Corresponding Driver Branch"). The notes give no Windows build number for that branch, so this document does not state one. The usability rule compares the CUDA version the driver reports with `cudaVersion` (13.5), so a driver that reports 13.0 to 13.4 (driver branches R580, R590, R595, R610 and R615, which the same table maps to CUDA 13.0 to 13.4) is refused for CUDA, with the reason shown, and Vulkan is used. NVIDIA's minor-version compatibility table lists 580 or later for the 13.x family, which the rule deliberately does not rely on.

Licence texts beside the runtime: `bin/cuda/LICENSE-NVIDIA-CUDA-EULA.txt` (the CUDA EULA with Attachment A, read 2026-12-18 from docs.nvidia.com/cuda/eula) and `bin/cuda/LICENSE-NVIDIA-ATTACHMENT-B.txt` (the whole of Attachment B). The hosting list for the CUDA set is in the ticket 20 comment.
