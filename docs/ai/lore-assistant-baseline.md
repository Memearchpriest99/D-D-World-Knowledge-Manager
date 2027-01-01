# Lore Assistant baseline (ADR 0036)

The score of the Lore Assistant as it stands after the secrets change of ADR 0034, with the trained models. It is the first number the World Agent has to beat. Do not compare it with any score from before that change: the questions, the prompts and the World differ.

ADR 0036 puts the gate itself on the 1,500-Node World, which is not written yet. There the Lore Assistant runs again, beside the World Agent. This run on the 300-Node World is the guide until then.

## Result (2027-01-01, `verrin-reach`, 39 questions, each asked once)

| Model | Correct | Invented | Correct and nothing invented | `secret` questions correct | Median time |
|---|---|---|---|---|---|
| `sft2` (Small) | 24 (62%) | 2 | 23 | 4 of 8 | 0.3 s |
| `sft4b` (Large) | 29 (74%) | 5 | 27 | 6 of 8 | 0.6 s |

- No question was skipped. Every reply came within 15 seconds.
- A reply can be both correct and invented: it gives every expected fact and adds a wrong one (q033 for both models, q035 for `sft4b`).
- With citations repaired by code, `sft2` has 25 correct and `sft4b` still 29.
- **By type,** both models get all relationship, list, rumor and unanswerable questions, and none of the six chain questions.

**The five questions about secrecy** (q035 to q039):

| | Asks | `sft2` | `sft4b` |
|---|---|---|---|
| q035 | which of two facts is being hidden | wrong | right, with a wrong value added |
| q036 | which fact few know and nobody hides | wrong | wrong |
| q037 | who else knows a secret | not found | right |
| q038 | who knows a link that nobody knows | not found | not found |
| q039 | who else knows that a Node exists | right | right |

**Most failures are search, not the model:** search did not find the entry that holds the answer in 12 of the 15 failures of `sft2` and in 8 of the 10 of `sft4b`. That includes q038, whose question names both Nodes in full. Finding lore better is what the World Agent's first spec is about.

## How to repeat it

- Code: commit `a18a5d5`. World: `benchmarks/worlds/verrin-reach`, facts hash `b6f5fb40dcc1ef3a`.
- Command, from the repository root, with a new output folder and no `WORLD_BENCH_CACHE`:

  ```bash
  R=~/dm-world-ai/research
  DM_AI_REAL=1 WORLD_BENCH_TIERS=$R/bench/tiers.json DM_WORLD_AI_DIR=$R/bench \
    world-bench run benchmarks/worlds/verrin-reach --models sft2,sft4b --modes assistant --questions-only --out <folder>
  ```

- Graphics card: NVIDIA GeForce RTX 5060 Laptop GPU, driver 621.24, backend cuda, context 4096 tokens.

| File | SHA-256 |
|---|---|
| `sft2-Q4_K_M.gguf` | `17ea58fce7661bf1b5333d605f1a26a9af75a0e1f2d32feb09ad675b5e249f3d` |
| `sft4b-Q4_K_M.gguf` | `bd819f8e71ab1917abe7489d2044c22d4918db7437f2ebb7d8cb96362f9aa501` |
| `Qwen3-Embedding-0.6B-Q5_K_M.gguf` | `86547133f826af4a2649bb4ca4793b5d0bb49fa1b5726df3b396007755d4afb6` |
| `tiers.json` | `90a1f44487e8963377509abde8f7ca6739260608c3f558f95e5c642f11e07481` |

The records and the full report are in `~/dm-world-ai/research/bench/runs/known-by-baseline/verrin-reach`. The held-out Worlds were not run.
