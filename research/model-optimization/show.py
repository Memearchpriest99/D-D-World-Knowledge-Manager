"""Prints the first replies of an answers file: show.py <file> <count> [characters]"""
import json, sys
sys.stdout.reconfigure(encoding="utf-8")
from llm import read_jsonl
for r in read_jsonl(sys.argv[1])[:int(sys.argv[2])]:
    try: t = json.dumps(json.loads(r["text"]), ensure_ascii=False)
    except Exception: t = "BROKEN " + r["text"][-200:]
    print(r["id"], t[:int(sys.argv[3]) if len(sys.argv) > 3 else 600])
