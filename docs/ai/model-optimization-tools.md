# Choosing and training the local models (ADR 0038)

Research tools, not part of the app. Models, data and results are in `~/dm-world-ai/research`, never in the repository. The tools are in `research/model-optimization/`; run the commands from there.

| Step | Command |
|---|---|
| Download the models | `bash download.sh` |
| Linux training tools | `setup_env.sh`, `fetch_base.sh`, `to_gguf.sh` (run in WSL) |
| Invent settings and phrases (Qwen3.5 9B) | `python ingredients.py 44`, then `python phrases.py` |
| Make Worlds and tasks (code) | `python compose.py 3 1`, then `python cache_worlds.py` |
| Word the tasks (Qwen3.5 9B) | `python word.py write` |
| Read them back (Gemma 4 E4B) | `python word.py check`, then `python word.py keep` |
| Benchmark prompts and checked targets | `python assemble.py 6` |
| Train | `train.py` in WSL; `--grpo` for reinforcement learning |
| Sample and score | `python rollout.py <gguf>`; `python screen.py <World folder> <model>...` |
| Reinforcement round | `python temper.py <rollouts> <out>`, then `bash grpo_round.sh <from> <to> <rollouts>` |
| 4B on an 8 GB card | `train.py --base Qwen/Qwen3.5-4B --four-bit --tokens 4200` |
| Official runs as a table | `python table.py --scores` |
| Tier file for the official benchmark | `python make_tiers.py [name=file.gguf]` |
