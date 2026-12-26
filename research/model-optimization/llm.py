"""Runs a local model with llama-server and asks it many things at once. Standard library only.

Answers are kept in a JSONL file by id, so a stopped run goes on where it was.
"""
import json, os, subprocess, sys, threading, time, urllib.error, urllib.request
from concurrent.futures import ThreadPoolExecutor, as_completed
from pathlib import Path

RESEARCH = Path(os.environ.get("DM_RESEARCH", "C:/Users/guych/dm-world-ai/research"))
SERVER = Path(os.environ.get("DM_LLAMA_SERVER",
              Path(os.environ.get("APPDATA", "")) / "app.dmworld.knowledgegraph/ai/bin/cuda/llama-server.exe"))
MODELS = {
    "qwen9b": RESEARCH / "Qwen3.5-9B-Q4_K_M.gguf",
    "gemma-e4b": RESEARCH / "gemma-4-E4B-it-Q4_K_M.gguf",
    "gemma-e2b": RESEARCH / "gemma-4-E2B-it-Q4_K_M.gguf",
    "granite3b": RESEARCH / "granite-4.2-3b-Q4_K_M.gguf",
}


class Server:
    """llama-server for one model with `slots` parallel answers of `context` tokens each."""

    def __init__(self, model, slots=6, context=4096, port=8137, extra=()):
        path = MODELS.get(model, Path(model))
        self.port = port
        self.slots = slots
        log = open(RESEARCH / f"server-{port}.log", "w", encoding="utf-8")
        self.flags = subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0
        self.lock, self.log, self.starts = threading.Lock(), log, 0
        self.command = (
            [str(SERVER), "-m", str(path), "-c", str(context * slots), "-np", str(slots), "-ngl", "99",
             "--fit", "off", "-fa", "on", "-b", "512", "-ub", "256", "--reasoning", "off", "--no-webui",
             "--host", "127.0.0.1", "--port", str(port), "--log-colors", "off", *extra])
        self.process = None

    def revive(self):
        """Starts the server again when it has stopped, for example because another program took the card's memory."""
        with self.lock:
            if self.process.poll() is not None:
                print("the server stopped; starting it again", flush=True)
                time.sleep(10)
                self.__enter__()

    def __enter__(self):
        self.starts += 1
        if self.starts > 8:
            raise SystemExit("the server keeps stopping")
        self.process = subprocess.Popen(self.command, stdout=self.log, stderr=subprocess.STDOUT, creationflags=self.flags)
        end = time.time() + 240
        while time.time() < end:
            if self.process.poll() is not None:
                raise RuntimeError(f"llama-server stopped, see server-{self.port}.log")
            try:
                with urllib.request.urlopen(f"http://127.0.0.1:{self.port}/health", timeout=2) as r:
                    if r.status == 200:
                        return self
            except (urllib.error.URLError, OSError):
                time.sleep(1)
        raise RuntimeError("llama-server did not get ready")

    def __exit__(self, *_):
        self.process.terminate()
        self.process.wait(30)

    def chat(self, messages, schema=None, max_tokens=512, temperature=0.0, seed=0, **more):
        body = {"messages": messages, "max_tokens": max_tokens, "temperature": temperature, "seed": seed,
                "chat_template_kwargs": {"enable_thinking": False}, **more}
        if schema:
            body["response_format"] = {"type": "json_schema", "json_schema": {"name": "reply", "schema": schema}}
        request = urllib.request.Request(f"http://127.0.0.1:{self.port}/v1/chat/completions",
                                         json.dumps(body).encode(), {"Content-Type": "application/json"})
        with urllib.request.urlopen(request, timeout=600) as r:
            answer = json.load(r)
        texts = [c["message"]["content"] for c in answer["choices"]]
        return texts if more.get("n") else texts[0], answer["usage"]["completion_tokens"]


def read_jsonl(path):
    path = Path(path)
    if not path.exists():
        return []
    out = []
    for line in path.read_text(encoding="utf-8").splitlines():
        try:
            out.append(json.loads(line))
        except json.JSONDecodeError:
            pass  # a line cut off by a stop
    return out


def ask_all(server, jobs, out):
    """Each job is {id, messages, schema?, max_tokens?, temperature?, seed?}. Appends {id, text} to `out`."""
    out = Path(out)
    out.parent.mkdir(parents=True, exist_ok=True)
    done = {r["id"] for r in read_jsonl(out)}
    left = [j for j in jobs if j["id"] not in done]
    lock, started, tokens, failed = threading.Lock(), time.time(), 0, 0

    def one(job):
        asked = {k: v for k, v in job.items() if k not in ("id",)}
        for attempt in range(3):
            try:
                return job["id"], *server.chat(**asked)
            except Exception as error:  # a slot that failed is asked again
                last = error
                time.sleep(1 + attempt)
                server.revive()
        return job["id"], None, str(last)

    with out.open("a", encoding="utf-8") as file, ThreadPoolExecutor(max(1, server.slots // (left[0].get("n", 1) if left else 1))) as pool:
        for n, future in enumerate(as_completed([pool.submit(one, j) for j in left]), 1):
            id_, text, used = future.result()
            with lock:
                if text is None:
                    failed += 1
                    print("failed", id_, used, flush=True)
                    if failed > 20 and failed > n / 2:
                        sys.exit("too many failures")
                    continue
                tokens += used
                file.write(json.dumps({"id": id_, "text": text}, ensure_ascii=False) + "\n")
                file.flush()
            if n % 25 == 0 or n == len(left):
                spent = time.time() - started
                print(f"{n}/{len(left)} {tokens / spent:.0f} tok/s, {spent / n * (len(left) - n) / 60:.1f} min left", flush=True)
    return {r["id"]: r["text"] for r in read_jsonl(out)}
