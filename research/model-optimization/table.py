"""The official runs as one table: DM_Score with the harness rules, per label, tier and World (ADR 0038)."""
import re, sys
from llm import RESEARCH, read_jsonl
sys.stdout.reconfigure(encoding="utf-8")
for run in sorted((RESEARCH / "bench/runs").glob("*/*")):
    text = (run / "report-harness.md").read_text(encoding="utf-8") if (run / "report-harness.md").exists() else ""
    ms = sorted(r["ms"] for r in read_jsonl(run / "records.jsonl") if "ms" in r)
    for line in text.splitlines():
        cells = [c.strip() for c in line.strip("| ").split("|")]
        if " Full" in line and len(cells) > 6 and cells[2].isdigit() or ("Full at" in line and "Saved" not in line):
            print(f"{run.parent.name:14} {run.name:24} {' | '.join(cells)[:150]}" + (f"  slowest {ms[-1] / 1000:.1f} s" if ms else ""))
