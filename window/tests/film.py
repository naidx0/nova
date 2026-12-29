"""Numbers of a film of a turn (`src/talk/film_tests.rs`): python3 film.py film-1440.jsonl

For each picture it takes the lines of words that were there before too and says how far they went, which of them look
otherwise now, and how many letters came."""

import json
import sys
from difflib import SequenceMatcher

LINE = 24.0


def place(line, scroll):
    """Where it is in the talk, whatever is scrolled."""
    return line[0] + scroll


def read(file):
    return [json.loads(line) for line in open(file)]


def letters(picture):
    return sum(len(line[4]) for line in picture["seen"]["lines"])


def pairs(old, new):
    """The same lines in two pictures, in their order. One that grows at its end is the same."""
    a, b = old["seen"]["lines"], new["seen"]["lines"]
    same = SequenceMatcher(None, [it[4] for it in a], [it[4] for it in b], autojunk=False)
    out, held, taken = [], set(), set()
    for block in same.get_matching_blocks():
        for i in range(block.size):
            if a[block.a + i][4].strip():
                out.append((a[block.a + i], b[block.b + i]))
                held.add(block.a + i)
                taken.add(block.b + i)
    # What is left over of both, by the place where it stands in the talk.
    for i, was in enumerate(a):
        if i in held or not was[4].strip():
            continue
        near = [
            (abs(it[0] + new["seen"]["y"] - was[0] - old["seen"]["y"]) + abs(it[1] - was[1]), j)
            for j, it in enumerate(b)
            if j not in taken
        ]
        near = min((it for it in near if it[0] < 14), default=None)
        out.append((was, b[near[1]] if near else None))
        if near:
            taken.add(near[1])
    return out


def main(file):
    film = read(file)
    steps, otherwise, came = [], [], []
    speed, jerks, back = 0.0, [], []
    for old, new in zip(film, film[1:]):
        ms, all = new["ms"], pairs(old, new)
        moved = sorted(b[0] - a[0] for a, b in all if b and a[4] == b[4])
        way = moved[len(moved) // 2] if moved else 0.0
        steps.append((ms, way))
        apart = {round(it - way, 1) for it in moved if abs(it - way) > 0.6}
        if way > 0.6:
            back.append((ms, way))
        jerks.append((abs(way - speed), ms, speed, way))
        speed = way
        for a, b in all:
            if b is None:
                if 0 < a[0] < old["seen"]["ends"]:
                    otherwise.append((ms, "gone", a[4], ""))
            elif a[4] != b[4] and not b[4].startswith(a[4]):
                otherwise.append((ms, "other words", a[4], b[4]))
            elif a[4] == b[4] and abs(a[2] - b[2]) > 0.6:
                otherwise.append((ms, f"width {a[2]:.0f} to {b[2]:.0f}", a[4], ""))
            elif abs(a[1] - b[1]) > 0.6:
                otherwise.append((ms, f"sideways {b[1] - a[1]:.0f}", a[4], ""))
            elif a[4] == b[4] and abs(b[0] - a[0] - way) > 0.6:
                otherwise.append((ms, f"by itself {b[0] - a[0] - way:.1f}", a[4], ""))
        more = letters(new) - letters(old)
        came.append((ms, max(more, 0), new["fed"] - old["fed"], len(apart)))

    print(f"{file}: {len(film) / 60:.1f} s, {sum(it['drawn'] for it in film)} of {len(film)} pictures ask to be drawn")
    print("\n(a) the page")
    big = [it for it in steps if abs(it[1]) > LINE]
    print(f"  more than a line in one picture: {len(big)}  {[(round(m), round(w, 1)) for m, w in big]}")
    print(f"  largest steps: {[(round(m), round(w, 1)) for m, w in sorted(steps, key=lambda it: -abs(it[1]))[:8]]}")
    print(f"  what one reads came down: {len(back)}  {[(round(m), round(w, 1)) for m, w in back][:12]}")
    print("  largest changes of its speed: " + str([(round(m), round(a, 1), round(b, 1)) for _, m, a, b in sorted(jerks)[:-9:-1]]))

    print("\n(b) letters")
    begins = [it["ms"] for it in film if any(w.endswith("begins") and w.split()[0] in ("answer", "line", "thought") for w in it["what"])]
    print(f"  streams begin at {[round(it) for it in begins]}")
    first = [next((round(m - at) for m, more, _, _ in came if m >= at and more), None) for at in begins]
    print(f"  the first letters after so many ms: {first}")
    begun = begins[-1]
    ends = next(it["ms"] for it in film if "answer ends" in it["what"])
    inside = [it for it in came if begun <= it[0] <= ends + 200]
    gaps, last = [], begun
    for ms, more, _, _ in inside:
        if more:
            gaps.append((ms - last, ms))
            last = ms
    fed, gap_in = begun, []
    for ms, _, got, _ in inside:
        if got:
            gap_in.append((ms - fed, ms))
            fed = ms
    row = lambda all: [(round(a), round(b)) for a, b in sorted(all)[:-6:-1]]
    print(f"  longest gaps (ms, at), seen: {row(gaps)}")
    print(f"  longest gaps (ms, at), come: {row(gap_in)}")
    print(f"  most letters in a picture, seen: {row([(it[1], it[0]) for it in inside])}")
    print(f"  most letters in a picture, come: {row([(it[2], it[0]) for it in inside])}")
    tenths = {}
    for ms, more, got, _ in inside:
        a = tenths.setdefault(int(ms // 100), [0, 0])
        a[0] += more
        a[1] += got
    print("  letters in each tenth of a second, seen: " + " ".join(str(it[0]) for it in tenths.values()))
    print("  letters in each tenth of a second, come: " + " ".join(str(it[1]) for it in tenths.values()))

    print(f"\n(c) drawn once and then otherwise: {len(otherwise)}")
    for ms, how, a, b in otherwise:
        print(f"  {ms:6.0f}  {how:18} {a[-60:]!r}" + (f" -> {b[-60:]!r}" if b else ""))

    print("\n(d) what the page does in the half second after")
    for i, it in enumerate(film):
        what = [w for w in it["what"] if w not in ("words", "mark", "command prints")]
        if what:
            after = [w for _, w in steps[max(i - 1, 0) : i + 30]]
            most = max(after, key=abs, default=0)
            print(f"  {it['ms']:6.0f}  {', '.join(what):32} goes {sum(after):7.1f}, at the most {most:6.1f} in one picture")


if __name__ == "__main__":
    main(sys.argv[1])
