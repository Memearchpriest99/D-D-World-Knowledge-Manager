# Model tier spike (Phase 3 ticket 02)

Findings from benchmarking the candidate models on the DM's machine, and the schema of the tier data file that ticket 03 reads. The data file is `data/ai/model-tiers.json`; the rule that uses it is ADR 0010.

## Status

- Tiers: **small** (Qwen3.5 2B, Q4_K_M) and **large** (Qwen3.5 4B, Q4_K_M). Both use one embedding model, Qwen3-Embedding-0.6B Q5_K_M.
- Qwen3.5 0.8B was measured and rejected (6 of 13 eval items; see below). It stays in the data file as a candidate, referenced by no tier.
- The eval is opt-in and local: `DM_MODEL_SPIKE=1 npm run model-spike -- --khazan <path>`. It is never run by `scripts/check.sh` or CI.

## Machine and toolchain

- GPU: NVIDIA GeForce RTX 5060 Laptop GPU, 8151 MiB total, driver 621.24. About 7.1 GB was free when the models loaded.
- llama.cpp: release **b12900** (build commit 441d04598), Windows x64 Vulkan build `llama-b12900-bin-win-vulkan-x64.zip` (sha256 `7434b12aca65439475cf5c91d7cc48d08c3e4ee13ca804aaab0dc21aae9e4585`, the digest published on the GitHub release).
- Installed at `C:/Users/guych/dm-world-ai/bin/llama-b12900-win-vulkan-x64/`. It contains `llama-server.exe`, `llama-bench.exe`, `llama-completion.exe`, `llama-quantize.exe` and the Vulkan backend. Its `llama-embedding` tool is not in this zip; the runner uses `llama-server` for embeddings.
- Models are in `C:/Users/guych/dm-world-ai/models/`. Checksums for the zip and every model are in `C:/Users/guych/dm-world-ai/SHA256SUMS`. Outside the repo, as the DM asked.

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

| Tier | Generation | Embedding | Footprint | Free VRAM needed (50% rule) |
| --- | --- | --- | --- | --- |
| small | Qwen3.5 2B Q4_K_M | Q5_K_M | 1853.2 MiB (1,943,158,129 B) | 3706.4 MiB (3,886,316,258 B) |
| large | Qwen3.5 4B Q4_K_M | Q5_K_M | 3454.5 MiB (3,622,274,335 B) | 6909.0 MiB (7,244,548,670 B) |

The hard cap is 4 GiB (4,294,967,296 B). The smallest tier is 1853 MiB, so the budget rule needs at least 3706 MiB of free device-local VRAM. An Intel UHD with 1.8 GB free gets a budget of about 900 MiB, which fits neither tier (and not the rejected 0.8B tier either, at about 1106 MiB). That device falls back to rule-based mode, as the spec expects.

## Generation quality and speed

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

## Judgement calls and gaps

- **Tiers are 2B and 4B.** The 0.8B model is measured and rejected on quality, not on size. It needs 1106 MiB with the shared embedding model, which would have served a GPU with 2.2 GB free.
- **Embedding context 512.** Public node text is a title, labels, a hook of at most 200 characters, and traits, so it stays well under 512 tokens. Ticket 03 should enforce this when it writes vectors. The earlier 2048-token run cost 224 MiB of KV for no change in recall.
- **Khazan is sparse.** The eval adds synthetic distractors, which is why the near-duplicate tests are real even though the test World's own content is thin.
- **Not measured.** Long-context prompt speed (a full retrieval context, or the onboarding harness summary), a second GPU (the Intel UHD), and a Vulkan memory-budget reading during a live load. Ticket 03 should check the budget with the real load path.
- **The eval is not a quality bar.** It is 13 generation items and 15 retrieval queries on one machine.
- **Q5_K_M is our own quantisation** of Qwen's official f16, produced with llama.cpp b12900. Its licence is the source's, Apache-2.0.
- **No llama-embedding binary** was needed; the runner uses `llama-server` for both models.

## Reproducing

```
DM_MODEL_SPIKE=1 npm run model-spike -- --khazan "$APPDATA/app.dmworld.knowledgegraph/worlds/Khazan.world.bak"
```

Copy Khazan.world before running and point `--khazan` at the copy. The runner opens it read only. It writes results to `C:/Users/guych/dm-world-ai/spike/results.json` and per-model server logs to `.../spike/logs/`. Options: `--device`, `--gen`, `--emb`, `--ctx`, `--embctx`, `--bin`, `--models`, `--out`.
