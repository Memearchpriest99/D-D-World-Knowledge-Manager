"""Has Qwen3.5 9B write each task as a DM would type it, and Gemma 4 E4B read it back (ADR 0038).

Usage: word.py write | word.py check | word.py keep
`write` and `check` need the GPU. `keep` applies the rules in code and writes data/kept.jsonl.
"""
import json, random, re, sys
from collections import Counter
from llm import RESEARCH, Server, ask_all, read_jsonl

DATA = RESEARCH / "data"
MARK = sys.argv[2] if len(sys.argv) > 2 else ""  # which set: "" or the mark given to compose.py
STYLES = ["one plain sentence", "one plain sentence", "a short instruction starting with a verb", "a hurried note with few words", "friendly and chatty",
          "a statement of the new fact, without asking for anything", "a polite question that asks for the change", "with a little of the story behind it first",
          "two short sentences", "precise and formal", "as someone thinking aloud", "as if telling a friend what happened at last night's session",
          "with the most important name first", "with the most important name last"]
ASKING = ["one plain question", "one plain question", "one plain question", "a few words, like a search", "chatty", "as an instruction, such as asking to be told or reminded",
          "as if in the middle of a session with players waiting", "precise and formal"]
text = {"type": "string"}


def limited(longest):
    return {"type": "string", "minLength": 3, "maxLength": longest}


def whole(**properties):
    return {"type": "object", "properties": properties, "required": list(properties), "additionalProperties": False}


def tasks():
    return read_jsonl(DATA / f"tasks{MARK}.jsonl")


def writing(task):
    rng = random.Random(task["id"])
    names = "; ".join(task["names"])
    if "ask" in task and "type" in task:
        hidden = f" Do not write the name {' or '.join([task["hidden"], *task.get("hidden_too", [])])}: describe it by the relationship." if task.get("hidden") else ""
        ask = (f"A game master asks an assistant a question about their own world.\nWhat they want to know: {task['ask']}\n"
               f"The answer: {task['truth']}\n\nThe notes above are bare: use natural English. Write in JSON:\n\"message\": the question as they would type it: {rng.choice(ASKING)}. "
               f"Write these names exactly as they are: {names}.{hidden} The question gives away nothing of the answer.\n"
               "\"reply\": the assistant's answer in one or two plain sentences, sure of itself, with only what the question asks for and no names but those it needs"
               + (", and with every name in it." if task["answerable"] else ".") + " Say so when it is a rumour or over now.")
    else:
        quoted = "".join(f" Include this word for word: {q}" for q in task.get("quotes", []))
        last = (f"\"reply\": the assistant's one question back to them, which asks {task['subject']}." if "expect_ask" in task else
                "\"reply\": one plain sentence in which the assistant says what it proposes to change, using the names.")
        ask = (f"A game master keeps a book of lore about their own world and types a message to the assistant that edits it.\nWhat they mean: {task['say']}\n\n"
               f"Write in JSON:\n\"message\": what they type, in this manner: {rng.choice(STYLES)}. Write these names exactly as they are: {names}.{quoted} "
               + (f"They have forgotten the name behind \"{task['clue']}\", so say it in that way, in natural words. " if task.get("clue") else "") +
               "What they mean is given in bare notes: put it in the natural English of a person at a keyboard, with other words and small words added "
               "where that reads better. Say everything that is meant and add nothing else that could be a change. Keep who does what to whom clear. "
               "Do not use quotation marks around relationships, and do not say \"relationship\", \"entry\" or \"record\" in every message.\n" + last)
    return {"id": task["id"], "temperature": 0.8, "top_p": 0.95, "min_p": 0.05, "seed": rng.randint(0, 9999), "max_tokens": 260,
            "schema": whole(message=limited(420), reply=limited(320)), "messages": [
                {"role": "system", "content": "You write realistic messages that game masters type. Answer in JSON."}, {"role": "user", "content": ask}]}


def written():
    out = {}
    for row in read_jsonl(DATA / f"written{MARK}.jsonl"):
        try:
            out[row["id"]] = {k: re.sub(r"\s+", " ", v).strip() for k, v in json.loads(row["text"]).items()}
        except (json.JSONDecodeError, AttributeError):
            pass
    return out


def has(text, name):
    short = re.sub(r"^the ", "", name.lower())
    return short in text.lower().replace("\u2019", "'")


def by_rule(task, words):
    """Why code alone refuses this wording, or None."""
    message, reply = words["message"], words["reply"]
    if any(not has(message, n) for n in task["names"]):
        return "a name is missing"
    if any(q.lower().rstrip(".") not in message.lower().replace("\u2019", "'") for q in task.get("quotes", [])):
        return "a quoted text is missing"
    if "it holds" in message or "that one \"" in message or "Whom or what" in message:
        return "it copies the note"
    if any(has(message, h) for h in [task.get("hidden"), *task.get("hidden_too", [])] if h):
        return "it names what it should describe"
    if "type" in task:
        if any(has(message, group[0]) for group in task["facts"] if not any(has(n, group[0]) for n in task["names"])):
            return "it gives the answer away"
        if task["answerable"] and any(not any(has(reply, s) for s in group) for group in task["facts"]):
            return "the reply misses a fact"
    if "type" in task and re.search(r"rumou?r", reply, re.I) and "rumour" not in task["truth"]:
        return "the reply makes up a rumour"
    if task.get("clue") and "expect_ask" in task and has(reply, task["hidden"]):
        return "the reply names what it cannot find"
    if "expect_ask" in task and "?" not in reply:
        return "the reply asks nothing"
    return None


def checking(task, words):
    rng = random.Random("check" + task["id"])
    if "type" in task:
        lore = task["lore"]
        ask = (f"Lore:\n{lore}\n\nQuestion: {words['message']}\n\nAnswer in JSON. \"known\": true only when the lore answers the question. "
               "\"answer\": the answer in a few words with every name in it, or an empty text.")
        schema = whole(known={"type": "boolean"}, answer={"type": "string", "maxLength": 260})
    else:
        options = [task["truth"], *task["others"], "None of these, or more than one of these, or a further change as well."]
        order = list(range(len(options) - 1))
        rng.shuffle(order)
        order.append(len(options) - 1)
        listed = "\n".join(f"{'ABCDE'[i]}. {options[o]}" for i, o in enumerate(order))
        ask = (f"A game master typed this to the assistant that edits their book of lore:\n\n{words['message']}\n\nWhich one of these did they mean?\n{listed}\n\n"
               "Mind who does what to whom, and whether something is new, has ended or was recorded wrongly. Answer in JSON with the letter.")
        schema = whole(letter={"type": "string", "enum": list("ABCDE"[:len(order)])})
        task["right"] = "ABCDE"[order.index(0)]
    return {"id": task["id"], "temperature": 0.0, "max_tokens": 160, "schema": schema, "messages": [{"role": "user", "content": ask}]}


def understood(task, words, answer):
    if "type" not in task:
        return answer["letter"] == task["right"]
    if not task["answerable"]:
        return not answer["known"]
    if not answer["known"]:
        return False
    if task.get("loose"):
        return bool(set(re.findall(r"[a-z]{5,}", answer["answer"].lower())) & set(re.findall(r"[a-z]{5,}", task["loose"].lower())))
    return all(any(has(answer["answer"], s) for s in group) for group in task["facts"])


def main(what):
    every, words = tasks(), written() if what != "write" else {}
    if what == "write":
        with Server("qwen9b", slots=8, context=2048) as server:
            ask_all(server, [writing(t) for t in every], DATA / f"written{MARK}.jsonl")
    elif what == "check":
        good = [t for t in every if t["id"] in words and not by_rule(t, words[t["id"]])]
        print(len(good), "of", len(every), "pass the rules")
        with Server("gemma-e4b", slots=8, context=3072) as server:
            ask_all(server, [checking(t, words[t["id"]]) for t in good], DATA / f"checked{MARK}.jsonl")
    else:
        answers, why, kept = {r["id"]: r["text"] for r in read_jsonl(DATA / f"checked{MARK}.jsonl")}, Counter(), []
        for t in every:
            kind = t.get("type") or t["kind"]
            if t["id"] not in words:
                why[(kind, "not written")] += 1
                continue
            reason = by_rule(t, words[t["id"]])
            if not reason:
                checking(t, words[t["id"]])
                try:
                    reason = None if understood(t, words[t["id"]], json.loads(answers.get(t["id"], "null"))) else "read back as something else"
                except (json.JSONDecodeError, TypeError, KeyError):
                    reason = "no read-back"
            why[(kind, reason or "KEPT")] += 1
            if not reason:
                kept.append({**t, **words[t["id"]]})
        with (DATA / f"kept{MARK}.jsonl").open("w", encoding="utf-8") as f:
            for t in kept:
                f.write(json.dumps(t, ensure_ascii=False) + "\n")
        for key in sorted(why):
            print(*key, why[key], sep=" | ")
        print(len(kept), "kept of", len(every))


if __name__ == "__main__":
    main(sys.argv[1])
