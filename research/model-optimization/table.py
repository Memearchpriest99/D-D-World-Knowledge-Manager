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
    # DM_Score with the harness rules: the row of each table whose columns are replies, correct without/with, invented without/with.
    if "--scores" in sys.argv:
        for part in re.split(r"^## ", text, flags=re.M)[1:]:
            rows = [[c.strip() for c in l.strip("| ").split("|")] for l in part.splitlines() if l.startswith("|")]
            if len(rows) > 2 and {"Correct with", "Invented with"} <= set(rows[0]):
                for row in rows[2:]:
                    r = dict(zip(rows[0], row))
                    n, x, y = (int(r[k]) for k in ("Replies", "Correct with", "Invented with"))
                    print(f"   {part.splitlines()[0]:18} {x}/{n} correct, {y} invented ({y / n:.1%}), DM_Score {(x / n + 1 - y / n) / 2:.3f}")
        leaks = sum("secret" in str(f).lower() or "leak" in str(f).lower() for r in read_jsonl(run / "records.jsonl") for f in (r.get("failures") or []) + (r.get("invented") or []))
        print("   secret leaks:", leaks)
