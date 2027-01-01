# Models are chosen by one score, then trained and pruned only if that is not enough

status: accepted (DM decision, 2026-12-25), in progress. Changes the pass bar of ADR 0033.

**Where it stands (DM, 2026-12-30).** Both tiers have a supervised model, and no building score passes. The work is not finished: training, benchmarking and fine-tuning continue later, so the limit of two rounds per tier no longer applies. The World Agent uses the trained models, and may ship them: the question about Claude's part below is settled. The trained 2B is poor at picking who a description means (ADR 0039), so whether it can do the reading step of ADR 0036 is measured first. If it cannot, the Small tier ships with search and citations only, until it is trained again.

This decides which local models the World Agent uses, how we improve them, and how we know an improvement is real. It covers research on invented Worlds. Nothing here changes what the app ships until a model wins.

## Why

Answering is close to good enough and building is not. Best results so far on the 700-Node World, which nothing was tuned on, with the lore that search finds:

| | Correct | Invented | DM_Score |
|---|---|---|---|
| 4B answering | 73/79 | 3/79 | 0.94 |
| 2B answering | 64/79 | 7/79 | 0.86 |
| 4B building | 49/90 | 30/90 | 0.61 |
| 2B building | 43/90 | 37/90 | 0.53 |

The building rows use a vote over three replies, which takes the 4B model just past the 45-second limit. Without the vote they are 0.56 and 0.46.

So the first goal is building, then the 2B model's invented answers. Speed and memory matter only when they buy quality.

## DM_Score

**DM_Score = ½ X + ½ (1 − Y)**, where X is the share of replies that are correct and Y the share with anything invented, both counted as ADR 0033 counts them.

- **To pass:** DM_Score of at least 0.85 and at most 10% invented. The leak limit went with ADR 0034. The invented limit is needed because the score alone would pass a model with 90% correct and 20% invented.
- Refusing everything scores about 0.5, so the useful range is 0.5 to 1.
- **Answering and building are scored apart and never averaged.** A tier gets building only when its building score passes.
- **An improvement counts** when the score rises by at least 0.05 on both the 300 and the 700-Node World. If only one rises, it is run again before deciding. With 30 building tasks, 0.05 can still be luck.

## Worlds

The original 1,500-Node World is the final exam. Nothing is trained or tuned on it, and only finalists run on it. It needs building tasks as well as questions. Everyday comparisons use the 300 and 700-Node Worlds.

## Order of work

Each step runs only if the tier still fails after the one before it.

1. **Compare ready-made models** on our current best setup.
2. **Settings** on the chosen models: compressed cache, longer context.
3. **Fine-tune** the chosen models.
4. **Prune** them, when we can name what the freed memory pays for.

### 1. Comparing models

Any model may compete if it is Apache-2.0 or MIT (ADR 0013) and runs in our pinned llama.cpp. The first six, all Apache-2.0:

| Model | Q4_K_M file | Compared for |
|---|---|---|
| Qwen3.5 2B | 1.4 GB | Small (today's) |
| Granite 4.2 3B | 2.2 GB | Small |
| Qwen3.5 4B | 3.0 GB | Large (today's) |
| Gemma 4 E2B | 3.1 GB | Large |
| Gemma 4 E4B | 5.0 GB | possible Huge |
| Qwen3.5 9B | 5.7 GB | possible Huge |

- Each does answering and building on both everyday Worlds, with both of our current recipes (the 2B model's and the 4B model's), and keeps its better result. One run each to screen, then three for the finalists.
- The recipes were tuned on Qwen, so another model that loses narrowly gets one round of prompt tuning before it is dropped.
- It starts when the building setup being worked on is frozen, because only one run can use the GPU.
- Small Qwen4 models join if they are released. None is out as of 2026-12-25.

**Choosing.** For each memory size, take the best building score among models that pass answering and ADR 0033's time limits. Within 0.05, the smaller model wins. Only chosen models are trained or pruned, and each tier uses one model for both jobs.

**Memory.** ADR 0010's limits (4 GiB, and half of the free video memory) do not limit this research. They stay in the app as they are. They are reconsidered at deployment, together with whether a Huge tier is worth adding. That needs a model that beats Large by 0.05.

### 2. Settings: a compressed cache for a longer context

Not run yet. This is the next model work (DM, 2026-12-30), because every share in ADR 0035 depends on it.

- llama.cpp can store the context cache in 8 bits (`--cache-type-k q8_0 --cache-type-v q8_0`), which needs flash attention switched on (`-fa on`). The app uses neither today.
- By calculation, the 4B model then fits about 14,000 tokens in the memory it may use now, against about 7,600 without. Nothing is measured. Only every fourth layer has a cache that can shrink.
- **First,** the same context of 4,096 with and without the 8-bit cache, to see what compression costs in quality.
- **Then** longer contexts: 8,192, and about 14,000 on the 4B model. More room does not have to help: the 2B model invents more as its prompt grows (ADR 0035).
- For each: DM_Score and invented answers on the 300 and 700-Node Worlds, time per answer, and measured memory, on CUDA and on Vulkan.
- The winner changes a tier's row, not the code. ADR 0010's memory limits stay.

### 3. Fine-tuning

- **Where:** on the DM's own GPU, starting with the smallest chosen model. The 4B model needs about 10 GB for 16-bit training and the card has 8, so what to do about larger models is decided after the first result. Nothing is rented.
- **What:** mostly building, with some answering mixed in. A trained model is rejected if its answering score drops by more than 0.02.
- **Data, with no hand-written examples:**
  1. Code invents a World and a change to it, so the right answer is known exactly.
  2. Qwen3.5 9B, running locally, writes the DM's request for that change in many styles: short, rambling, with typos, spread over several messages.
  3. Gemma 4 E4B reads the request back into changes. The example is kept only when they match the original.
- **Never used:** a user's World, a benchmark World, or anything Claude wrote.
- **Method:** supervised fine-tuning (LoRA) on the checked examples first. Then reinforcement learning (GRPO) from that result, because code can score a building reply exactly: the reward is built from the same correct and invented checks as DM_Score, on generated tasks only, never on benchmark ones. Reinforcement learning is kept only if it beats the supervised model.
- **Claude's part.** Anthropic's consumer terms restrict using Claude to build competing products, "including to develop or train" AI models. Whether that covers writing the generator and training code for this app is unclear, and Anthropic has not been asked yet. The DM decided on 2026-12-25 to start anyway. Claude writes code only; none of its text becomes training data. The question should be settled before a trained model is shipped.
- **Two training rounds per tier.** If building still fails, that tier ships with answering only, and the building ADR decides what to do instead.

### 4. Pruning

Structured pruning only. It leaves a smaller ordinary model, so it needs no sparse-matrix library: llama.cpp links the CUDA runtime and cuBLAS, which we already ship, and not cuSPARSE. Unstructured pruning would need sparse support that our engine does not have.

What the pinned build (b12900) can load, from reading its source:

| Method | Qwen3.5 | Gemma 4 |
|---|---|---|
| Trim the vocabulary | Yes, with a rebuilt word list | Yes, the same |
| Remove layers | Yes, but its pattern of layer types must be written correctly into the file. `llama-quantize --prune-layers` updates only the layer count. | Riskier: some layers reuse another layer's cache |
| Narrow the layers | Yes, by the same amount in every layer | Can differ per layer |

- **Loading comes first.** Each pruned shape must load and answer on both CUDA and Vulkan before any retraining is spent on it.
- Layer removal and narrowing are tested at about 10% and 25%, on the 2B model first, and need retraining to recover. So they need step 3's setup.
- **The control:** a pruned model must beat the same model simply compressed further to the same size. Otherwise pruning gained nothing.
- Trimming the vocabulary could free about 437 MiB on the 4B model (calculated). It may hurt invented names, which the benchmark must show.

## Shipping our own model file

- It passes the bar that its tier failed before. Otherwise it is not worth hosting and maintaining.
- It is hosted in the project's model release with a pinned checksum (ADR 0011), so the promise of one download source holds.
- It carries the original licence and a notice that we changed it (Apache-2.0, section 4).
- Its recipe (base model, data generator version, seeds, settings) is kept so it can be rebuilt.

## Known gaps

- Granite 4.2 3B needs more memory than Qwen3.5 2B. Under today's half rule, by estimate, the Small tier would need about 6 GB of free video memory instead of about 4, which would shut out small cards. If it wins, a more compressed copy is tried too. No equally small Apache-2.0 rival was found.
- Which support exists for training Qwen3.5 on Windows is unclear. Linux under WSL is the likely route.
- No pruned model has been loaded, and no memory use is measured for Granite, Gemma or Qwen3.5 9B.
- Gemma 4 may keep part of its file in ordinary memory, so its video memory use could be lower than its file size.
- Two models checking each other can share a blind spot. Requests that both misread the same way would pass.
