#!/usr/bin/python3 -I
"""One fake program per computer. The ledger is outside the session so restarts cannot hide duplicate turns."""
import json
import os
from pathlib import Path
import sys
import time

program = Path(__file__)
args = sys.argv[1:]


def send(**data):
    print(json.dumps(data), flush=True)


def record(event):
    with program.with_name("received").open("a") as log:
        print(event, file=log)


if program.name == "codex":
    for line in sys.stdin:
        msg = json.loads(line)
        if "id" not in msg:
            continue
        method = msg["method"]
        if method in ("turn/start", "turn/steer"):
            record(method)
        send(id=msg["id"], result={
            "initialize": {"userAgent": "nova/0.180.0"},
            "account/read": {"requiresOpenaiAuth": False},
            "model/list": {"data": [{"id": "local", "displayName": "Laptop model"}]},
        }.get(method, {}))
    sys.exit()

home = os.environ.get("CLAUDE_CONFIG_DIR")
signed = not home or Path(home, "in").is_file()
if args[:2] == ["auth", "status"]:
    send(loggedIn=signed)
    sys.exit(not signed)
if args == ["--version"]:
    print("2.1.400 (Claude Code)")
    sys.exit()
model = args[args.index("--model") + 1] if "--model" in args else "opus"
catalog = [{"value": key, "displayName": label} for key, label in [("opus", "Opus 5.6"), ("sonnet", "Sonnet 5.6")]]
used = {"utilization": 21 if home else 47, "resets_at": time.strftime("%Y-%m-%dT%H:%M:%S+00:00", time.gmtime(time.time() + 7200))}
holding = False
for line in sys.stdin:
    msg = json.loads(line)
    if msg["type"] == "control_request":
        request = msg["request"]
        op = request["subtype"]
        if op == "set_model":
            model = request["model"]
        result = {
            "initialize": {"claude_code_version": "2.1.400", "commands": [], "models": catalog},
            "get_usage": {"rate_limits_available": True, "subscription_type": "pro", "rate_limits": {"five_hour": used}},
            "generate_session_title": {"title": "The shop"},
        }.get(op, {})
        send(type="control_response", response={"subtype": "success", "request_id": msg["request_id"], "response": result})
        if op == "interrupt" and holding:
            record("stopped")
            sys.exit()
        continue
    if msg["type"] != "user":
        continue
    prompt = msg["uuid"]
    text = " ".join(part.get("text", "") for part in msg["message"]["content"] if isinstance(part, dict))
    word = text.strip().split()[-1]
    account = Path(home).name if home else "first"
    record(f"{account} {model} {word}" + (" steer" if holding else ""))
    if word == "checkout" and os.environ.get("NOVA_TEST_DUPLICATE"):
        record(f"{account} {model} {word}")
    send(type="system", subtype="init", session_id="s", model=model, user_message_uuids=[prompt])
    send(type="user", isReplay=True, uuid=prompt, message={"role": "user", "content": []})
    holding = word in ["shop", "stop"]
    answer = {"shop": "Looking at the shop.", "stop": "Watching the orders."}.get(word, f"I checked the {word}.")
    send(type="assistant", parent_tool_use_id=None, uuid=prompt, session_id="s",
         message={"id": prompt, "role": "assistant", "content": [{"type": "text", "text": answer}]})
    if not holding:
        send(type="result", subtype="success", is_error=False, result=answer, session_id="s", terminal_reason="completed",
             usage={"input_tokens": 10, "output_tokens": 5}, user_message_uuids=[prompt])
