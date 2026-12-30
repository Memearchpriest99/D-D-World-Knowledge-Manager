"""Builds every World file once, in several processes, so that later calls read them from the cache."""
import subprocess
from assemble import BENCH, DATA
folders = [f for f in sorted((DATA / "worlds").iterdir())]
for f in folders:
    if not (f / "questions.json").exists():
        (f / "questions.json").write_text("[]")
parts = [folders[i::4] for i in range(4)]
runs = [subprocess.Popen([str(BENCH), "requests", *[p.as_posix() for p in part], "--out", str(DATA / f"none-{i}.jsonl")]) for i, part in enumerate(parts)]
print([r.wait() for r in runs])
for i in range(4):
    (DATA / f"none-{i}.jsonl").unlink(missing_ok=True)
print(len(list((DATA / "world-cache").glob("*.world"))), "cached")
