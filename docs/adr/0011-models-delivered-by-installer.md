# Models are delivered by our installer, not chosen or downloaded by the user

status: completed

Most DMs are not technical, so the app must work without the user finding or installing models from Hugging Face. A small installer detects the GPU and fetches what the GPU needs (the inference backend, the shared embedding model and the matching tier's generation model) from our own pinned, checksummed release assets, with a progress bar. Model files are split to stay under GitHub Releases' 2 GiB per-file limit. An all-in-one offline installer was rejected as unneeded.

**Amendment (Phase 3, ticket 08).** The download runs inside the app rather than in a separate installer program. The Windows installer installs the app; whenever the tier the app would load has missing or damaged files (on first launch, or after a damaged file is found), the AI panel and the AI banner offer the download. The tier is the one the supervisor would load (`Ai::tier_to_install`): the same GPU choice and 50% budget rule (ADR 0010), so only that tier's generation model and the shared embedding model are fetched.

- **Pinned assets.** `data/ai/model-assets.json` is built into the app. It lists every file with its size, sha256 and licence, split into parts that are each a release asset under 2 GiB (`scripts/model-release/pack.mjs` builds it from local files, 1 GiB parts). It is validated against the tier file at start-up and in tests: each model file's checksum, size and Apache-2.0 or MIT licence must equal the tier file's (ADR 0013), and every tier's models must be delivered. The llama.cpp engine (`llama-server` and its libraries) is listed too and is fetched only when the model folder has no engine, so development folders keep their own release folder.
- **Where from is configuration.** A part's URL is the manifest's `baseUrl` plus its name, or the part's own `url`. `DM_WORLD_MODEL_BASE_URL` overrides `baseUrl`. Integrity never depends on the host: every part and every whole file is checked against the pinned sha256. An empty `baseUrl` means downloads are not set up, and the panel says to place the files by hand.
- **Resume and checks.** Parts are fetched into `<model folder>/downloads` and resumed with HTTP Range after a dropped connection, a cancel or a restart. A part that fails its checksum is fetched again once; a second failure deletes it and stops with a plain message. Joined files are checked with the sidecar's `file_sha256`, which also fills its checksum cache. Nothing is installed until its checksum matches.
- **Network code is isolated.** Downloading lives in the `model-delivery` crate, the only crate that uses the network. Inference stays local (ADR 0006).
- **Logging.** The plan, every retry and resume, each installed file, and a failure with its reason are logged with origin `engine` (ADR 0021), so a diagnostic bundle explains a download that stopped.

Hosting: the pinned assets are the `models-v1` release of this repository (`baseUrl` in `data/ai/model-assets.json`). A new model set means a new release tag, a re-run of `scripts/model-release/pack.mjs` and a new `baseUrl`. The opt-in test `crates/model-delivery/tests/real_release.rs` (DM_REAL_DOWNLOAD=1) installs the small tier from the hosted release.

If the tier the app would load later changes (free VRAM dropped, or the GPU changed), the same check finds that tier's files missing and the panel offers that download; no reinstall is needed.

## Known gaps

- If the release assets are removed from GitHub, downloads fail with a plain message after one retry per part. Recovery is a new release tag and `baseUrl` (above); it is not automated.
- The word "tier" here means a model size band (ADR 0010), not a Tier in the GLOSSARY sense (a level of the graph hierarchy); the clash is accepted.
