#!/usr/bin/env python3
"""Holds what Nova counted beside what T3 Code counted on the same computer, over the same time: by program and by model, each
kind of token, sessions, and dollars at the list prices. Both are counted here a second time and in another way than either
does it. Of T3 Code it opens the two files with its counts and nothing else; Antigravity is not in them. It only reads, and
says nothing but numbers and names of models.
  compare-usage.py <Nova's logs.db> [--days 90] [--prices <LiteLLM's list>] [--by-day] [--why]"""
import argparse, collections, datetime, json, pathlib, re, sqlite3, time

ask = argparse.ArgumentParser()
ask.add_argument("logs")
ask.add_argument("--t3", default=str(pathlib.Path.home() / ".t3/userdata"))
ask.add_argument("--days", type=int, default=90)
ask.add_argument("--prices")
ask.add_argument("--by-day", action="store_true")
ask.add_argument("--why", action="store_true", help="the models whose numbers differ, by day, by what only one of them has")
ask = ask.parse_args()
KINDS = ["input", "written", "read", "output", "thinking"]
QUARTER = 900_000


def theirs():
    """Each answer once: the largest of each kind that any log says of it, and the first one's time, model and session."""
    logs, until, answers = {}, 0, {}
    for name in ["usage-scan-cache-v23.json", "usage-scan-cache-v23.json.changes"]:
        path = pathlib.Path(ask.t3) / name
        if path.exists():
            it, until = json.loads(path.read_text()), path.stat().st_mtime * 1000
            # What changed replaces the same log in the other file.
            logs |= {at: (log, it["models"], it["sessions"]) for at, log in it["files"].items()}
    for at, (log, models, sessions) in logs.items():
        for n, row in enumerate(log["r"] + log["t"]):
            if len(row) == 3:
                continue
            row += [None] * (15 - len(row))
            when, model, session, new, read, written, output, thinking, name, cost, speed, priced_as, _, hour, _ = row
            kinds = [new, written, read, output, thinking, hour or 0]
            name = name.replace(":advisor:", " ").replace(":", " ", 1) if name and log["p"] == "claude" else name or (at, n)
            has = answers.setdefault((log["p"], name), [when, models[model], sessions[session], kinds, cost, speed, at])
            has[3] = [max(both) for both in zip(has[3], kinds)]
            has[4] = max((it for it in (has[4], cost) if it is not None), default=None)
    return answers, until


def ours():
    db = sqlite3.connect(pathlib.Path(ask.logs).resolve().as_uri() + "?mode=ro", uri=True)
    sql = """SELECT agent, name, at, model, session, input, kept, cached, wrote, thought, hour, cost, speed, tokens
             FROM answers JOIN talks ON talks.id = talk"""
    for agent, name, at, model, session, *kinds, cost, speed, tokens in db.execute(sql):
        kinds[0] += max(0, tokens - kinds[0] - kinds[1] - kinds[3])
        yield (agent.split("@")[0], name), [at, model, session, kinds, cost and cost / 1e6, speed, None]


prices = json.loads(pathlib.Path(ask.prices).read_text()) if ask.prices else {}


def rates(it, end, usual, factor=1):
    """Of input, cache write, cache read, output, cache write for an hour: what is not said follows from the usual ones."""
    get = lambda name: it.get(f"{name}{end}")
    first = get("input_cost_per_token")
    last = get("output_cost_per_token")
    last = usual[3] if last is None and usual and "above" in end else last
    if first is None or last is None:
        return None
    also = lambda name, n, other: get(name) if get(name) is not None else usual[n] / usual[0] * first if usual and usual[0] else other
    write = also("cache_creation_input_token_cost", 1, first)
    hour = also("cache_creation_input_token_cost_above_1hr", 4, write)
    return [factor * n for n in (first, write, also("cache_read_input_token_cost", 2, first), last, hour)]


def dollars(answer, known={}):
    _, model, _, (new, written, read, output, _, hour), cost, speed, _ = answer
    if cost is not None:
        return cost
    if model not in known:
        name = model.lower().split("[")[0]
        known[model] = prices.get(name) or prices.get(f"gemini/{name}") or prices.get(f"xai/{name}")
    if not (it := known[model]):
        return None
    if not (usual := rates(it, "", None)):
        return None
    steps = sorted({int(n) for n in re.findall(r"input_cost_per_token_above_(\d+)k_tokens", " ".join(it))}, reverse=True)
    step = next((f"_above_{n}k_tokens" for n in steps if new + written + read > n * 1000), "")
    base = rates(it, step, usual) or usual
    fast = (it.get("provider_specific_entry") or {}).get("fast")
    if speed == 1:
        base = [fast * n for n in base] if fast else rates(it, step + "_priority", base) or rates(it, "_priority", usual) or base
    if speed == 2:
        base = rates(it, step + "_ultrafast", base) or rates(it, "_ultrafast", usual) or base
    hour = min(hour, written)
    return new * base[0] + (written - hour) * base[1] + read * base[2] + output * base[3] + hour * base[4]


t3, until = theirs()
until -= until % QUARTER
since = until - ask.days * 86_400_000
sides = [dict(ours()), t3]
sums = collections.defaultdict(lambda: [[0] * 7, [0] * 7])
sessions = collections.defaultdict(lambda: [set(), set()])
day = lambda at: datetime.date.fromtimestamp(at / 1000).isoformat()
for side, all in enumerate(sides):
    for (program, _), it in all.items():
        if since <= it[0] < until:
            cost = dollars(it)
            for key in [(program, ""), (program, it[1])] + [(program, "day " + day(it[0]))] * ask.by_day:
                to = sums[key][side]
                for n, more in enumerate(it[3][:5] + [cost or 0, 1]):
                    to[n] += more
                sessions[key][side].add(it[2])
print(f"{ask.days} days until {datetime.datetime.fromtimestamp(until / 1000):%Y-%m-%d %H:%M}, tokens in millions")
print(f"{'':52}{'all':>10}" + "".join(f"{it:>10}" for it in KINDS) + f"{'answers':>10}{'sessions':>10}{'dollars':>12}")
for key, both in sorted(sums.items(), key=lambda it: (it[0][0], it[0][1] != "", it[0][1])):
    if sum(both[0][:4]) + sum(both[1][:4]) == 0:
        continue
    for side, name in enumerate(["Nova", "T3"]):
        its = both[side]
        row = "".join(f"{n / 1e6:10.2f}" for n in [sum(its[:4])] + its[:5]) + f"{its[6]:10}{len(sessions[key][side]):10}{its[5]:12.2f}"
        print(f"{key[0] + ' ' + key[1] if side == 0 else '':46}{name:6}{row}")
    part = lambda a, b: f"{100 * (a - b) / b:+.2f}%" if b else "-"
    pairs = [(sum(both[0][:4]), sum(both[1][:4]))] + [(both[0][n], both[1][n]) for n in range(5)]
    pairs += [(both[0][6], both[1][6]), tuple(map(len, sessions[key])), (both[0][5], both[1][5])]
    print(f"{'':52}" + "".join(f"{part(*it):>{12 if n == 8 else 10}}" for n, it in enumerate(pairs)))
if ask.why:
    # Nova keeps a hash of each name, and only the names of Claude Code are the same for both.
    import uuid
    t3 = {(program, uuid.uuid5(uuid.NAMESPACE_OID, name).bytes): it for (program, name), it in t3.items() if program == "claude"}
    nova = {key: it for key, it in sides[0].items() if key[0] == "claude"}
    within = lambda it: since <= it[0] < until
    for title, one, other in [("only Nova has", nova, t3), ("only T3 has", t3, nova)]:
        left = [it for key, it in one.items() if key not in other and within(it)]
        days = collections.Counter()
        for it in left:
            days[day(it[0]), it[1]] += sum(it[3][:4])
        print(f"{title}: {len(left)} answers, {sum(days.values()) / 1e6:.2f} M:", [(*key, round(n / 1e6, 2)) for key, n in days.most_common(8)])
    differ = [(a, t3[key]) for key, a in nova.items() if key in t3 and within(a) and a[3] != t3[key][3]]
    print("both have, with other numbers:", len(differ), [(a[3], b[3]) for a, b in differ[:4]])
    print("in another session:", sum(a[2] != t3[key][2] for key, a in nova.items() if key in t3 and within(a)))
