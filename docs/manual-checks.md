# Manual checks: what only a real machine or a person can prove

This is the one list of what the automated suite (`scripts/check.sh`, `npm run e2e`) cannot prove. Other documents point here rather than repeating items. The step-by-step procedure for a clean Windows machine is in [clean-machine-checklist.md](clean-machine-checklist.md), and the human smoke steps for the app's screens are in [manual-smoke-checklist.txt](manual-smoke-checklist.txt).

## Tags

- `needs-hardware`: needs a GPU or machine the project does not have. So far every GPU run used one machine, an NVIDIA RTX 5060 Laptop GPU with 8 GB and driver 621.24.
- `needs-install`: needs the installed build, a clean Windows machine, or the hosted `models-v1` release.
- `needs-human`: needs a person's judgement, a wording or owner decision from the DM, or legal review.

## How to read an item

Each item gives who runs it, on what machine, what to look at, and **last checked**: the date of the last recorded run, or `never` when no run is recorded. Dates are the dates recorded in the source ticket or its branch commits. Source tickets live in `.scratch/`, which is private and gitignored, so a clone may not have them. They are cited as `post-v1 NN` (`.scratch/post-v1/issues/NN-*.md`), `process-retro` and `v1-readiness` likewise.

Gaps a test could close, such as the over-budget refusal on CUDA that has no end-to-end test (post-v1 25), are not manual checks and are not listed here.

## needs-hardware

1. **CUDA on NVIDIA cards other than the RTX 5060 Laptop.**
   - Who and where: someone with an NVIDIA GPU, run on the chosen driver branches.
   - Look at: CUDA is chosen on a current driver; the first start is quick; the self-test passes; a reply is generated. A driver reporting CUDA 13.0 to 13.4 is refused with the readable reason and Vulkan takes over.
   - Last checked: 2026-12-18, RTX 5060 Laptop, driver 621.24 only (post-v1 10, 20).

2. **Driver library loads (`nvcuda.dll`, `nvml.dll`) on other machines.** `nvml.dll` is loaded from System32 only. `nvcuda.dll` comes from the user's driver and is never bundled (ADR 0013).
   - Who and where: a machine with no NVIDIA driver, one with an old driver, and one with a current driver.
   - Look at: the app never chooses CUDA without a usable `nvcuda.dll`, and picks Vulkan when the driver is missing or too old.
   - Last checked: 2026-12-18, RTX 5060 Laptop only, where NVML loaded from System32 (post-v1 25).

3. **NVML free-memory reading on other cards and drivers.**
   - Look at: the NVML free figure agrees with `nvidia-smi` during and after a model load.
   - Last checked: 2026-12-18, RTX 5060 Laptop only: NVML 7211 MiB against `nvidia-smi` 7212 MiB (post-v1 25).

4. **Real model load measured with NVML, and the CUDA context overhead.**
   - Look at: after a real load `measured_bytes` is no longer 0 on CUDA, and the post-load budget check is meaningful. Each CUDA process adds about 108 MiB that the footprints do not include (post-v1 10). Decide whether that matters.
   - Last checked: the overhead was measured on 2026-12-18 on the RTX 5060 Laptop. No real model load has been measured through NVML: never (post-v1 25).

5. **Backend benchmark verdict on other GPUs.** The benchmark runs only when two backends are usable (post-v1 11).
   - Look at: the verdict the panel shows, and that CUDA stays unless Vulkan is clearly faster, per the threshold in post-v1 11. The embedding result follows host load, so repeat on a quiet machine.
   - Last checked: 2026-12-18, one machine only. The result was mixed and close (post-v1 10).

6. **Vulkan on AMD and Intel GPUs.** The clean-machine checklist names AMD and Intel GPUs, and the brief names Intel Arc.
   - Look at: AMD and Intel pick Vulkan, the tier is chosen by free VRAM, a model loads and answers, and the benchmark is skipped (post-v1 08, 11).
   - Last checked: never.

7. **Cards with 4 to 6 GB free VRAM, and the large tier on bigger cards.**
   - Look at: the small tier is chosen; no tier larger than half the free VRAM is fetched; the large tier loads and answers on a bigger card.
   - Last checked: never on these cards (post-v1 06).

8. **Machines with no usable GPU.**
   - Look at: the AI panel says AI is unavailable and the rest of the app works. No model is fetched (ADR 0010, clean-machine checklist step 7).
   - Last checked: never.

9. **Other programs' GPU memory, live.** NVML reports no per-process GPU memory on the RTX 5060 Laptop under WDDM, so the notice uses total used minus this app.
   - Look at: the live AI panel, with another program holding VRAM, shows a sensible byte total and no per-program count. CUDA only.
   - Last checked: the NVML reading was taken on 2026-12-18. No live panel run: never (post-v1 31).

## needs-install

10. **The installed build on a clean Windows machine.** The NSIS installer built once on 2026-12-18 (post-v1 05). Follow clean-machine checklist steps 1 to 8: install, the AI panel offers the right tier, download, cancel and resume, a question answered from a seeded World, offline use, a CPU-only machine, and a damaged model file.
    - Last checked: never installed or run on a clean machine (post-v1 05, 06, 12; v1-readiness 04).

11. **Licences page and notice paths in the installed build.** Settings lists the app and fonts, and each engine and model, with notice texts read from disk. The resource folder is taken as the exe folder on Windows, from Tauri's source (post-v1 32).
    - Look at: each notice text opens from the installed folder; missing or damaged notices are named as such.
    - Last checked: 2026-12-18, in a dev build only. Installed build: never (post-v1 32, 12).

12. **Model and engine download through the installed app's UI.** The 2026-12-18 run used the engine level on an empty folder: 28 files, 1,937,827,955 bytes, checksums verified independently, a cancel at about 67 MB in-process, then a resume (post-v1 06).
    - Look at: the AI banner offers the download; progress shows; files land in the model folder; cancel then resume continues rather than restarts; a killed process mid-download leaves nothing half-installed.
    - Last checked: 2026-12-18 at engine level. UI controls not exercised; a killed process not tested (post-v1 06).

13. **CUDA download from the hosted `models-v1` release on a clean folder.** Ticket 20's Answer records the 31 CUDA files as uploaded with digests matching the manifest. The download from the hosted release has not been run.
    - Look at: an NVIDIA machine plans CUDA, fetches the 31 files, the checksums match, and the self-test passes.
    - Last checked: never (post-v1 20, 09).

## needs-human

14. **Legal reading: an Apache-2.0 project shipping NVIDIA Attachment A files.** ADR 0013 takes the cautious reading and asks that someone with legal competence confirm it before the first CUDA release. If it fails, ADR 0013's fallback applies (CUDA not bundled).
    - Last checked: never (ADR 0013, post-v1 20 item 1, post-v1 09 blocker 2). ADR 0013 says this is not legal advice.

15. **End-user terms (ADR 0013 condition 4).** The licence screen shows `end-user-terms.txt` from the app data folder when present, else a placeholder. The DM must write the terms, consistent with the CUDA EULA, protecting NVIDIA's IP and users' privacy and legal rights (post-v1 32 item 1, post-v1 20 item 2).
    - Last checked: never.

16. **A named owner for reports to NVIDIA (condition 5).** No owner is named (post-v1 32 item 2, post-v1 20 item 3).
    - Last checked: never.

17. **NVIDIA licence source in the manifest.** The CUDA EULA and Attachment B notices have no source URL in `data/ai/model-assets.json`. The URL is in ADR 0013. Adding it is a DM decision (post-v1 32 item 3).
    - Last checked: never.

18. **Attachment B whole or filtered, and the EULA indemnity and liability cap.** The full Attachment B text is pinned. The DM must confirm that, and accept the indemnity and cap in ADR 0013 item 8 (post-v1 20 items 4 and 5).
    - Last checked: never.

19. **Minimum Windows driver build for CUDA 13.5.** NVIDIA's table maps CUDA 13.5 to driver branch R620 on Windows, but no Windows build number was recorded. Confirm it from NVIDIA's driver notes before any release note quotes one (post-v1 20 item 6).
    - Last checked: never.

20. **Installer required-entries list.** The implementer chose which licence entries the installer must contain. The DM must confirm the list (post-v1 05).
    - Last checked: 2026-12-18 (inspector run on the built installer). Confirmation: never.

21. **Qwen licence texts on the hosted release.** `LICENSE-Qwen3.5-2B.txt` and `LICENSE-Qwen3.5-4B.txt` must be uploaded to `models-v1`, or the 2B and 4B downloads fail on the notice part. Waiting for the DM's go-ahead (post-v1 17, open item 1; this ticket is outside the nine the list was built from, and is added because it blocks the clean-folder download in item 12).
    - Last checked: never.

22. **Licence text for Qwen3-Embedding-0.6B.** The publisher has none, so no text is pinned. DM decision (post-v1 17, open item 2; outside the nine listed tickets, as above).
    - Last checked: never.

23. **Human UI and UX checks.** These wait for the joint evaluation (v1-readiness spec). Covered by `docs/manual-smoke-checklist.txt`, "Human checks (keep)":
    - Looks, layout, spacing, type, the legend's wording, and whether each screen reads clearly.
    - Feel of motion: the Reset layout glide, the Show more load and the action bar's transition.
    - Readability in dark mode and with increased contrast: colours, the focus ring, and dashed or dotted Edges.
    - The Windows file dialog for Open World…, and Windows animation and reduced-motion settings on a real session.
    - Last checked: never recorded.

24. **Screen reader on the Tier keyboard flow.** Assigning and moving Tiers by keyboard, read aloud (post-v1 09 brief).
    - Last checked: never.

25. **Smoke-list items with no automated check yet.** These are in `docs/manual-smoke-checklist.txt`, "Not yet automated": header Tab order; Custom Labels and the Node list filter; Edge creation in the Edges list and Tab child creation; drag and hover-card; Tier keyboard assignment; tree edge routing and outline keys; proposal control labels; hop chips persisting after reopen; the 31-minute automatic Checkpoint; schema 7 upgrade. Per v1-readiness 03, hop chips, the 31-minute Checkpoint and the schema 7 upgrade are only missing tests and could be automated.
    - Last checked: never recorded.

## Closed since the ticket 09 list

These were open in post-v1 09 and are no longer manual checks:

- First CUDA start took 202 s on CUDA 12.4. CUDA 13.5 starts in 21.6 s on the RTX 5060 Laptop (post-v1 20).
- `measured_bytes` read 0 on CUDA. An NVML reader replaces it (post-v1 25). Item 3 covers other cards.
- CUDA footprints were provisional copies of Vulkan figures. They are measured (post-v1 10).
- The CUDA pin is 13.5, and its files are uploaded to `models-v1` (post-v1 20). The download itself is item 13.
