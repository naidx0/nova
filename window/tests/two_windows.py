"""A tab with a web page goes into a window of its own, in the real program where nobody sees it (`unseen.py`):
python3 tests/two_windows.py <nova-window with the harness> <folder for pictures, `times`, `over` or `alone`>

What was typed in the page, how far one had read and what the page itself remembers has to be there in the second window. Both
windows have to stand there again at the next start, and when one is closed Nova stays."""
import json, os, pathlib, re, subprocess, sys, time

import unseen
from browses import Nova, Part, must
from unseen import until

LOCKED = '"CGSSessionScreenIsLocked"=Yes' in subprocess.run(["ioreg", "-n", "Root", "-d1"], capture_output=True, text=True).stdout
if LOCKED:
    # All but the pictures can be seen there too.
    print("the screen is locked: no pictures")
    unseen.awake = lambda: None
    os.environ["NOVA_UNSEEN_LOCKED"] = "seen"

TYPED = "Salted butter"


class Two(Nova):
    def windows(self): return list(dict.fromkeys(re.findall(r"^WINDOW (\d+)", self.log(), re.M)))

    def names(self, name):
        """The tabs of one of the windows. The next lines go to that one."""
        self.do(f"target {name}", rest=0.1)
        return [re.sub(r"^tab-", "", it.get("id") or "") for it in self.all(".tab")]

    def picks(self, line):
        """A line of the menu that is open."""
        its = must([it for it in self.all("[role=menuitem]") if line in json.dumps(it)], f"the menu has no {line}: {self.text('[role=menuitem]')[:600]}")
        x, y, wide, high = its[0]["rect"]
        self.do(f"click {x + wide / 2} {y + high / 2}", rest=0.1)

    def page_is(self): return self.js("JSON.stringify([text.value,Math.round(scrollY),window.kept||0])")


def shots(n, to, name):
    """Each window by its number, as it stands there."""
    if LOCKED: return
    to.mkdir(parents=True, exist_ok=True)
    for at, number in enumerate(n.windows()):
        subprocess.run(["screencapture", "-x", "-o", "-l", number, str(to / f"{name}-{at + 1}.png")], check=False)


def first_picture(p):
    """From the press to the first picture of the new window, five times. That it has the talk is held by
    `the_talk_is_in_the_first_picture_of_the_new_window`."""
    n = p.n = Two(p.exe, p.home, NOVA_UNSEEN_DRAWS="1")
    n.do('type "stays here"', rest=0.2)
    all_ = []
    for time_ in range(5):
        n.do("target main", 'click "#new-tab"', f'type "say Bread number {time_}"', "key Enter", rest=0.2)
        must(until(lambda: f"Bread number {time_}" in n.text(".pane.on .answer")), "no answer")
        time.sleep(0.5)
        had = len(n.windows())
        n.do('click ".pane.on button[aria-label=More]"', rest=0.5)
        pressed = time.monotonic()
        n.picks("Move to its own window")
        must(until(lambda: len(n.windows()) > had), "no window")
        number = n.windows()[-1]
        shown = must(until(lambda: re.findall(rf"^SHOWN {number} ([\d.]+)", n.log(), re.M)), "no picture")
        opened = float(re.findall(rf"^WINDOW {number} \d+ ([\d.]+)", n.log(), re.M)[0])
        all_.append((round((opened - pressed) * 1000), round((float(shown[0]) - pressed) * 1000)))
        time.sleep(0.5)
    n.end()
    print("ms from the press until the window is there, and until its first picture:", *all_)


def comes_over(p):
    """From the hand that comes over the other window to its next picture, eight times, and how many pictures a second it has
    while the hand goes on there. That the held tab is in that picture is held by
    `a_tab_that_is_let_go_over_another_window_is_in_its_row`."""
    n = p.n = Two(p.exe, p.home, NOVA_UNSEEN_DRAWS="1")
    n.do('type "say Bread"', "key Enter", 'click "#new-tab"', 'type "say Garden"', "key Enter", rest=1)
    n.do('click ".pane.on button[aria-label=More]"', rest=0.5)
    n.picks("Move to its own window")
    must(until(lambda: len(n.windows()) > 1), "no window")
    time.sleep(1)
    n.do("target main", "resize 1290 810", 'click "#new-tab"', 'type "say Song"', "key Enter", rest=2)
    number = n.windows()[-1]
    drawn = lambda since: [at for at in map(float, re.findall(rf"^SHOWN {number} ([\d.]+)", n.log(), re.M)) if at > since]
    x, y, wide, high = n.box(".tab.on")
    x, y = x + wide / 2, y + high / 2
    n.mouse("move", x, y); n.mouse("down", x, y)
    for step in range(1, 5): n.mouse("drag", x + (1000 - x) * step / 4, y + (400 - y) * step / 4)
    late = []
    for _ in range(8):
        n.mouse("drag", 1000, 400); time.sleep(1.5)
        came = time.monotonic()
        n.mouse("drag", 1300, 400)
        late.append(round((must(until(lambda: drawn(came)), "no picture")[0] - came) * 1000))
    since = time.monotonic()
    for step in range(200): n.tells("mouse", "drag", 1300, 300 + step, 1, rest=0.004)
    many = len(drawn(since)) / (time.monotonic() - since)
    n.end()
    print("ms from the hand over it to its next picture:", *late, " pictures a second while the hand goes on:", round(many))


def alone(p):
    """The small window under the hand, that shows what is held between two windows: what it costs, and that it is gone."""
    n = p.n = Two(p.exe, p.home, NOVA_UNSEEN_DRAWS="1")
    n.do('type "say Bread"', "key Enter", 'click "#new-tab"', 'type "say Garden"', "key Enter", rest=3)
    pid = str(n.run.pid)
    mb = lambda: float(re.findall(r"phys_footprint: ([\d.]+) MB", subprocess.run(["footprint", pid], capture_output=True, text=True).stdout)[0])
    x, y, wide, high = n.box(".tab.on")
    x, y = x + wide / 2, y + high / 2
    # The system keeps the number of a window that is closed, so those are counted that somebody answers for.
    def held():
        all_ = subprocess.run(["heap", pid], capture_output=True, text=True, check=True).stdout
        return int(must(re.search(r"^ *(\d+) .*WindowDelegate", all_, re.M), "no window at all")[1])
    n.mouse("move", x, y); n.mouse("down", x, y); n.mouse("drag", x, y + 200); n.mouse("up", x, y + 200); time.sleep(1.5)
    rests, before, out, after, times = held(), mb(), [], [], []
    for turn in range(5):
        had = len(n.windows())
        n.mouse("move", x, y); n.mouse("down", x, y); n.mouse("drag", x, y + 200); time.sleep(0.3)
        came = time.monotonic()
        n.mouse("drag", 700, -200)
        must(until(lambda: len(n.windows()) > had, 3), "nothing is under the hand")
        shown = lambda: [at for at in map(float, re.findall(rf"^SHOWN {n.windows()[-1]} ([\d.]+)", n.log(), re.M)) if at > came]
        must(until(shown, 3), "it has no picture")
        times.append(round((shown()[0] - came) * 1000))
        time.sleep(0.7)
        must(held() == rests + 1, lambda: f"{held()} windows, and {rests} before")
        out.append(mb())
        if turn % 2:
            n.do("key Escape", rest=0.1)
            n.mouse("up", 700, -200)
        else:
            n.mouse("drag", 700, 400)
            n.mouse("up", 700, 400)
        must(until(lambda: held() == rests, 4), "it is still there")
        time.sleep(0.8)
        after.append(mb())
    # Let go before its window could open.
    n.mouse("move", x, y); n.mouse("down", x, y); n.mouse("drag", x, y + 200); time.sleep(0.3)
    n.mouse("drag", 700, -10); n.mouse("up", 700, -10); time.sleep(1)
    must(held() == rests, "one is left of a quick hand")
    print("MB before", before, "out", *out, "after", *after, " ms to its picture:", *times)
    n.end()


def walk(p, to):
    n = p.n = Two(p.exe, p.home)
    n.do('type "Which bread keeps longest?"', rest=0.3)
    n.opens(p.at + "/fields")
    n.js(f"document.body.style.height='4000px';text.value={json.dumps(TYPED)};window.kept=7;scrollTo(0,240);1")
    is_ = json.dumps([TYPED, 240, 7], separators=(",", ":"))
    must(until(lambda: n.page_is() == is_), lambda: f"the page is not as it was made: {n.page_is()}")
    before = len(n.names("main"))
    shots(n, to, "1-before")

    def goes():
        n.do('click ".pane.on button[aria-label=More]"', rest=0.5)
        shots(n, to, "2-menu")
        n.picks("Move to its own window")
        must(until(lambda: len(n.windows()) > 1, 20), "no second window")
        time.sleep(1.5)
        shots(n, to, "3-two")
        left, there = n.names("main"), n.names("large")
        must(len(left) == before - 1, f"the first has {len(left)} tabs of {before}")
        must(len(there) == 1, f"the second has {len(there)} tabs")
    p.does("a tab goes into a window of its own", goes)
    p.does("its page goes along as it was", lambda: must(n.page_is() == is_, lambda: f"it is {n.page_is()}"))

    def asks():
        n.js("text.value+=' on rye';1")
        must(n.js("text.value") == TYPED + " on rye", "nothing more can be written in it")
    p.does("the page works on in the second window", asks)

    def again():
        time.sleep(2.5)
        n.end()
        q = p.n = Two(p.exe, p.home)
        must(until(lambda: len(q.windows()) > 1, 20), "only one window comes back")
        time.sleep(1.5)
        shots(q, to, "4-again")
        must(len(q.names("large")) == 1, "the second came back without its tab")
    p.does("both windows are there after a restart", again)

    def pulls():
        """With the pointer: out of the row of the first window and over what one sees of the second, 32 points beside it."""
        q = p.n
        q.do("target main", "resize 1290 810", 'click "#new-tab"', 'type "say Pulled over"', "key Enter", rest=1.5)
        had, there = len(q.names("main")), len(q.names("large"))
        q.do("target main", rest=0.1)
        x, y, wide, high = q.box(".tab.on")
        x, y = x + wide / 2, y + high / 2
        q.mouse("move", x, y); q.mouse("down", x, y)
        for step in range(1, 9): q.mouse("drag", x + (1300 - x) * step / 8, y + (400 - y) * step / 8)
        time.sleep(0.4)
        q.do("target large", rest=0.1)
        must(q.has(".carried"), "the second window does not show what is over it")
        q.mouse("up", 1300, 400)
        must(until(lambda: len(q.names("large")) == there + 1, 8), lambda: f"the second has {len(q.names('large'))} tabs of {there + 1}")
        must(len(q.names("main")) == had - 1, "the first one has it still")
        must(len(q.windows()) == 2, "a third window opened")
        q.do("target large", rest=0.3)
        must("Pulled over" in q.text(".pane.on .talk"), "its talk is not there")
        shots(q, to, "6-pulled")
    p.does("a tab is pulled into the other window", pulls)

    def closed():
        q = p.n
        q.do("target large", "resize 1500 900", rest=0.8)
        q.tells("close", rest=1.5)
        must(not q.does("target large").get("ok"), "the second is still there")
        q.do("target main", rest=0.3)
        must(q.run.poll() is None, "Nova ended with it")
        shots(q, to, "5-closed")
    p.does("one is closed and Nova stays", closed)


if __name__ == "__main__":
    p = Part(pathlib.Path(sys.argv[1]).resolve(), "two", None)
    try:
        if sys.argv[2] == "times": first_picture(p)
        elif sys.argv[2] == "over": comes_over(p)
        elif sys.argv[2] == "alone": alone(p)
        else: walk(p, pathlib.Path(sys.argv[2]))
    finally: p.ends()
    sys.exit(1 if p.red else 0)
