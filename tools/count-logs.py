#!/usr/bin/env python3
"""Counts what Claude and Codex wrote down of their sessions, by itself and in another way than the engine does: all of it at
once, in memory. A test holds the engine to it.  count-logs.py claude <folder> | codex <folder>  prints {"model": tokens}."""
import collections, json, pathlib, sys


def lines(folder):
    for path in sorted(pathlib.Path(folder).rglob("*.jsonl")):
        model = ""
        for text in path.read_text().split("\n")[:-1]:
            try:
                it = json.loads(text)
            except ValueError:
                continue
            if isinstance(it, dict):
                model = it["payload"]["model"] if it.get("type") == "turn_context" else model
                yield it, model


def claude(folder):
    answers = {}
    for it, _ in lines(folder):
        if it.get("type") == "assistant":
            message, usage = it["message"], it["message"]["usage"]
            tokens = usage["input_tokens"] + usage.get("cache_creation_input_tokens", 0) + usage["output_tokens"]
            name = message["id"], it.get("requestId")
            answers[name] = message["model"], max(tokens, answers.get(name, ("", 0))[1])
    return answers.values()


def codex(folder):
    answers = {}
    for it, model in lines(folder):
        info = it.get("payload", {}).get("info")
        if it.get("type") == "event_msg" and info:
            last = info["last_token_usage"]
            name = json.dumps([info, model], sort_keys=True)
            answers[name] = model, last["input_tokens"] - last["cached_input_tokens"] + last["output_tokens"]
    return answers.values()


all = collections.Counter()
for model, tokens in {"claude": claude, "codex": codex}[sys.argv[1]](sys.argv[2]):
    all[model] += tokens
print(json.dumps(all, sort_keys=True))
