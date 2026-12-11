# Models are delivered by our installer, not chosen or downloaded by the user

status: pending

Most DMs are not technical, so the app must work without the user finding or installing models from Hugging Face. A small installer detects the GPU and fetches what that GPU needs from our own pinned, checksummed release assets, with a progress bar: the inference backend (ADR 0007), the embedding model, and the generation model for the matching VRAM class (ADR 0010). If the app later picks a different VRAM class at startup (for example free VRAM dropped, or the GPU changed), it fetches that class's model through the same mechanism rather than requiring a reinstall. Model files are split to stay under GitHub Releases' 2 GiB per-file limit. An all-in-one offline installer was rejected as unneeded.

"VRAM class" here means the model size band of ADR 0010, not a Tier in the GLOSSARY sense (a level of the graph hierarchy).

**Integrity.** Each asset has a checksum per part and one for the reassembled file, both pinned in the model data file. A failed or interrupted download resumes or retries per part, and a file whose checksum does not match is discarded, never loaded.

## Known gaps

- Behaviour when GitHub is unreachable, rate-limits the download, or an asset has been removed is not specified beyond "AI is unavailable until the fetch succeeds".
- No decision yet on how a pinned model is updated (new asset, new checksum, data-file update) without a new app release.
