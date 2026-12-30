"""LoRA training of a Qwen3.5 model on one 8 GB card.

Supervised:     train.py --data sft.jsonl --out <folder> [--epochs 2]
Reinforcement:  train.py --data rollouts.jsonl --adapter <folder> --out <folder> --grpo

A supervised line is {"messages": [...], "reply": "..."}. A GRPO line also has "advantage" (the reward less the mean of its
group, over the group's spread): the loss is the clipped ratio of GRPO, with a small pull towards the policy that sampled.
Only the reply's tokens go through the output layer, which saves most of the memory of a 248,000 word vocabulary.
"""
import argparse, json, math, os, random, time
import torch
import torch.nn.functional as F
from peft import LoraConfig, PeftModel, get_peft_model
from transformers import AutoModelForCausalLM, AutoTokenizer

p = argparse.ArgumentParser()
p.add_argument("--base", default="Qwen/Qwen3.5-2B")
p.add_argument("--data", required=True)
p.add_argument("--out", required=True)
p.add_argument("--adapter")
p.add_argument("--grpo", action="store_true")
p.add_argument("--epochs", type=float, default=2)
p.add_argument("--lr", type=float, default=2e-4)
p.add_argument("--rank", type=int, default=32)
p.add_argument("--tokens", type=int, default=9000, help="tokens in one step on the card, padding included")
p.add_argument("--batch", type=int, default=16, help="examples in one optimizer step")
p.add_argument("--longest", type=int, default=4096)
p.add_argument("--kl", type=float, default=0.05, help="pull towards the policy that sampled")
p.add_argument("--clip", type=float, default=0.2)
p.add_argument("--steps", type=int, default=0, help="stop after this many optimizer steps")
p.add_argument("--four-bit", action="store_true", help="QLoRA: the base is held in 4 bits, for a model that does not fit in 16")
p.add_argument("--no-checkpointing", action="store_true")
p.add_argument("--seed", type=int, default=1)
a = p.parse_args()
random.seed(a.seed), torch.manual_seed(a.seed)
torch.backends.cuda.matmul.allow_tf32 = True

tok = AutoTokenizer.from_pretrained(a.base)
if a.four_bit:
    from transformers import BitsAndBytesConfig
    model = AutoModelForCausalLM.from_pretrained(a.base, dtype=torch.bfloat16, attn_implementation="sdpa", device_map={"": 0}, quantization_config=
        BitsAndBytesConfig(load_in_4bit=True, bnb_4bit_quant_type="nf4", bnb_4bit_use_double_quant=True, bnb_4bit_compute_dtype=torch.bfloat16))
    for q in model.parameters():
        q.requires_grad_(False)
else:
    model = AutoModelForCausalLM.from_pretrained(a.base, dtype=torch.bfloat16, attn_implementation="sdpa").to("cuda")
model.config.use_cache = False
if a.adapter:
    model = PeftModel.from_pretrained(model, os.path.expanduser(a.adapter), is_trainable=True)
else:
    names = {n.split(".")[-1] for n, m in model.named_modules() if isinstance(m, torch.nn.Linear)} - {"lm_head"}
    print("LoRA on", sorted(names))
    model = get_peft_model(model, LoraConfig(r=a.rank, lora_alpha=a.rank, target_modules=sorted(names), task_type="CAUSAL_LM"))
for q in model.parameters():
    if q.requires_grad:
        q.data = q.data.float()
if not a.no_checkpointing:
    model.enable_input_require_grads()
    model.gradient_checkpointing_enable(gradient_checkpointing_kwargs={"use_reentrant": False})
model.train()
inner = model.get_base_model()
body, head = inner.model, inner.lm_head


def encode(row):
    head_ = tok.apply_chat_template(row["messages"], tokenize=False, add_generation_prompt=True, enable_thinking=False)
    prompt = tok(head_, add_special_tokens=False)["input_ids"]
    reply = tok(row["reply"] + "<|im_end|>", add_special_tokens=False)["input_ids"]
    return prompt + reply, len(prompt), row.get("advantage", 1.0)


rows = [encode(json.loads(line)) for line in open(a.data, encoding="utf-8")]
before = len(rows)
rows = [r for r in rows if len(r[0]) <= a.longest and r[2] != 0]
print(f"{len(rows)} examples of {before}, mean {sum(len(r[0]) for r in rows) / len(rows):.0f} tokens, longest {max(len(r[0]) for r in rows)}")


def cut(rows):
    """Batches of `batch` examples of like length, each cut into pieces that fit on the card."""
    order = sorted(rows, key=lambda r: len(r[0]) + random.random() * 200)
    batches = [order[i:i + a.batch] for i in range(0, len(order), a.batch)]
    random.shuffle(batches)
    for batch in batches:
        pieces, piece = [], []
        for r in batch:
            if piece and max(len(x[0]) for x in piece + [r]) * (len(piece) + 1) > a.tokens:
                pieces.append(piece)
                piece = []
            piece.append(r)
        yield pieces + [piece], sum(len(r[0]) - r[1] for r in batch), len(batch)


def logprobs(piece, grad=True):
    """The log probability of every reply token, flat, and which example each belongs to."""
    width = max(len(r[0]) for r in piece)
    ids = torch.full((len(piece), width), tok.pad_token_id or 0)
    mask = torch.zeros_like(ids)
    for i, (t, _, _) in enumerate(piece):
        ids[i, :len(t)], mask[i, :len(t)] = torch.tensor(t), 1
    rows_ = torch.cat([torch.full((len(t) - n,), i) for i, (t, n, _) in enumerate(piece)])
    at = torch.cat([torch.arange(n - 1, len(t) - 1) for t, n, _ in piece])
    ids, mask, rows_, at = ids.cuda(), mask.cuda(), rows_.cuda(), at.cuda()
    with torch.set_grad_enabled(grad), torch.autocast("cuda", torch.bfloat16):
        hidden = body(input_ids=ids, attention_mask=mask).last_hidden_state[rows_, at]
        logits = head(hidden)
    return -F.cross_entropy(logits.float(), ids[rows_, at + 1], reduction="none"), rows_


old = {}
if a.grpo:  # what the sampling policy gave each token, before anything is trained
    model.eval()
    started = time.time()
    for pieces, _, _ in cut(rows):
        for piece in pieces:
            lp, which = logprobs(piece, grad=False)
            for i, r in enumerate(piece):
                old[id(r)] = lp[which == i].cpu()
    model.train()
    print(f"old probabilities in {time.time() - started:.0f} s", flush=True)

steps = a.steps or math.ceil(len(rows) / a.batch * a.epochs)
trained = [q for q in model.parameters() if q.requires_grad]
optimizer = torch.optim.AdamW(trained, lr=a.lr, weight_decay=0.0, betas=(0.9, 0.99), fused=True)
warm = min(20, max(1, steps // 10))
schedule = torch.optim.lr_scheduler.LambdaLR(optimizer, lambda s: min((s + 1) / warm, 0.1 + 0.9 * 0.5 * (1 + math.cos(math.pi * min(1, s / steps)))))
print(f"{sum(q.numel() for q in trained) / 1e6:.1f}M trained numbers, {steps} steps", flush=True)

step, started, seen, total = 0, time.time(), 0, []
mark = (started, 0)
while step < steps:
    for pieces, reply_tokens, count in cut(rows):
        loss_sum = 0.0
        for piece in pieces:
            lp, which = logprobs(piece)
            if a.grpo:
                was = torch.cat([old[id(r)] for r in piece]).cuda()
                gain = torch.tensor([r[2] for r in piece], device="cuda")[which]
                lengths = torch.bincount(which, minlength=len(piece))[which]
                ratio = (lp - was).exp()
                kept = torch.minimum(ratio * gain, ratio.clamp(1 - a.clip, 1 + a.clip) * gain)
                kl = (ratio - 1) - (lp - was)
                loss = ((-kept + a.kl * kl) / lengths).sum() / count
            else:
                loss = -lp.sum() / reply_tokens
            loss.backward()
            loss_sum += loss.item()
            seen += sum(len(r[0]) for r in piece)
        torch.nn.utils.clip_grad_norm_(trained, 1.0)
        optimizer.step(), schedule.step(), optimizer.zero_grad(set_to_none=True)
        step += 1
        total.append(loss_sum)
        if step % 25 == 0 and step < steps:  # so that a stop does not lose everything
            model.save_pretrained(a.out)
        if step % 10 == 0 or step == steps or step <= 3:
            spent = time.time() - started
            print(f"step {step}/{steps} loss {sum(total[-10:]) / len(total[-10:]):.4f} {seen / spent:.0f} tok/s (now {(seen - mark[1]) / max(1e-9, time.time() - mark[0]):.0f}) "
                  f"{torch.cuda.max_memory_allocated() / 2**30:.1f} GiB {spent / step * (steps - step) / 60:.1f} min left", flush=True)
            mark = (time.time(), seen)
        if step >= steps:
            break
model.save_pretrained(a.out)
tok.save_pretrained(a.out)
print("saved", a.out)
