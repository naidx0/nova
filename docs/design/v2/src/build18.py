#!/usr/bin/env python3
"""Build docs/design/v2/round-18.html from src/base17.html plus src/app18.js and src/app18.css.

src/base17.html is round 17 exactly as it was verified (sha256 153812ba5e112387..., after the person names came out), frozen here so round 17 and its
build chain could be deleted. This script is the only thing that reads it. Round eighteen answers
the review of round seventeen and is the HTML the GPUI port copies pixel for pixel:

1. The composer after Grok Build: a round plus, one model pill, a mic, a round send. The picker is favourites first;
   clicking a model slides Claude's effort slider open under the list (squared track, dot stops, tall rectangular thumb, Faster
   and Smarter), remembered per model; Ultracode fills the track gray into violet in fine pixels.
2. People wear fine dithered 3D spheres; Pilots wear open-bot-avatar silhouettes in ten pure geometric shapes, flat,
   never dithered, and say which model and effort they run on.
3. Running threads read Working with the ring, or Waiting with the dots, then the clock, with no loading line; idle,
   paused and failed titles dim. A running subagent wears a ring, square or circle and its name shimmers; opening one
   shows its conversation (the prompt at the top, its steps and words, its own composer with worktree and model under
   it), never a telemetry panel. A subagent is a coding worker, never a Pilot.
4. Tools: tabs, a plus that searches, plain cards, a Running strip. No helper prose.
5. The Nova menu, the plus menu and Ctrl K all open. Channel details and Traces fold into groups.
6. Command Center cards, machines that unfold with notify and schedule, memory rows with hits, scope, recency,
   lookup and outcome, edited in place as four plain sections; audit rows fold open in place. Customize with real logos and violet Connect
   buttons. Settings 980 by 680 with Search Settings and cards. Screens fade in within 160 ms.
"""
import hashlib
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SRC = ROOT / "src"
BASE = (SRC / "base17.html").read_text(encoding="utf-8")
assert hashlib.sha256(BASE.encode("utf-8")).hexdigest().startswith("153812ba5e112387"), "src/base17.html is not the verified round 17"
CSS = (SRC / "app18.css").read_text(encoding="utf-8")
JS = (SRC / "app18.js").read_text(encoding="utf-8")

parts = {}
for chunk in re.split(r"^//@@ ", JS, flags=re.M)[1:]:
    name, _, body = chunk.partition("\n")
    parts[name.strip()] = body
assert set(parts) == {"GLOBAL", "NB", "BOOT", "CLICK", "SCENE"}, parts.keys()

# real product marks: simple-icons (CC0), drawn in the brand colour, or in ink where the brand colour is near black;
# Figma is its own five shapes in its own five colours
raw = json.loads((SRC / "brand_logos18.json").read_text(encoding="utf-8"))
INK = {"github", "notion", "sentry", "slack"}
LOGOS = {k: f'<svg viewBox="0 0 24 24" fill="{"currentColor" if k in INK else v["hex"]}"><path d="{v["d"]}"/></svg>' for k, v in raw.items() if k != "_source"}
LOGOS["figma"] = ('<svg viewBox="0 0 38 57"><path d="M19 0H9.5a9.5 9.5 0 0 0 0 19H19Z" fill="#F24E1E"/><path d="M19 0h9.5a9.5 9.5 0 0 1 0 19H19Z" fill="#FF7262"/>'
                  '<path d="M19 19H9.5a9.5 9.5 0 0 0 0 19H19Z" fill="#A259FF"/><circle cx="28.5" cy="28.5" r="9.5" fill="#1ABCFE"/><path d="M19 38H9.5A9.5 9.5 0 1 0 19 47.5Z" fill="#0ACF83"/></svg>')


def replace_one(src: str, old: str, new: str, label: str, count: int = 1) -> str:
    n = src.count(old)
    assert n == count, f"Expected {count} match ({label}), found {n}"
    return src.replace(old, new)


def replace_last(src: str, old: str, new: str, label: str) -> str:
    i = src.rfind(old)
    assert i >= 0, f"no match ({label})"
    return src[:i] + new + src[i + len(old):]


def sub_one(src: str, pattern: str, new: str, label: str) -> str:
    out, n = re.subn(pattern, lambda _m: new, src, count=1, flags=re.S)
    assert n == 1, f"pattern ({label}) found {n}"
    return out


out = BASE

# ---------- the originals round eighteen wraps or replaces keep a second name ----------
for old, new, label, count in [
    ("const DAV = {", "const DAV17 = {", "DAV", 1),
    ("const DAV_IDS = Object.keys(DAV);", "const DAV_IDS17 = Object.keys(DAV17);", "DAV_IDS", 1),
    ("function davSvg(id, c, size, style = 'dither') {", "function davSvg17(id, c, size, style = 'dither') {", "davSvg", 1),
    ("const autoMark = (k) =>", "const autoMark17 = (k) =>", "autoMark", 1),
    ("function person(k, s = 20) {", "function person17(k, s = 20) {", "person", 1),
    ("function avatarSvg(id, c, size) {", "function avatarSvg17(id, c, size) {", "avatarSvg", 2),
    ("function tileSvg(name, size, state) {", "function tileSvg17(name, size, state) {", "tileSvg", 1),
    ("function tileOf(shape, c, size) {", "function tileOf17(shape, c, size) {", "tileOf", 1),
    ("function delegated(t) {", "function delegated17(t) {", "delegated", 1),
    ("function rail(view) {", "function rail17(view) {", "rail", 1),
    ("function list(o) {", "function list17(o) {", "list", 1),
    ("function chat(key) {", "function chat17(key) {", "chat", 1),
    ("function agent(id) {", "function agent17(id) {", "agent", 1),
    ("function row(t, cur) {", "function row17(t, cur) {", "row", 1),
    ("function tAbout(key) {", "function tAbout17(key) {", "tAbout", 1),
    ("function panel(kind, tool, id, sub, room) {", "function panel17(kind, tool, id, sub, room) {", "panel", 1),
    ("function customizePage() {", "function customizePage17() {", "customizePage", 1),
    ("function settingsBody() {", "function settingsBody17() {", "settingsBody", 1),
    ("function status(t) {", "function status17(t) {", "status", 1),
    ("function titlebar(app) {", "function titlebar17(app) {", "titlebar", 1),
    ("function inspector(k) {", "function inspector17(k) {", "inspector", 1),
    ("  function insOpen(app, k) {", "  function insOpen17(app, k) {", "insOpen", 1),
    ("const settingsPage = () =>", "const settingsPage17 = () =>", "settingsPage", 1),
    ("function tfFlow() {", "function tfFlow17() {", "tfFlow", 1),
    ("function ccMemory16() {", "function ccMemory17() {", "ccMemory16", 1),
    ("  function mpOpen(btn) {", "  function mpOpen17(btn) {", "mpOpen", 1),
    ("  function mpDraw(keepQ) {", "  function mpDraw17(keepQ) {", "mpDraw", 1),
    ("  function effSet(level, focus) {", "  function effSet17(level, focus) {", "effSet", 1),
    ("if (sc === 'picker')", "if (sc === 'picker17')", "round 17 picker scene", 1),
]:
    out = replace_one(out, old, new, label, count)
out = replace_last(out, "function overview(id) {", "function overview17(id) {", "overview")
out = replace_last(out, "function ccControl() {", "function ccControl17() {", "ccControl")
out = replace_last(out, "function ustrip(t) {", "function ustrip17(t) {", "ustrip")

# ---------- Tools carries no helper prose, not even in code round eighteen replaces ----------
out = replace_one(out, 'data-add-tab title="Open a tool" aria-label="Open a tool"', 'data-add-tab aria-label="Open"', "plus tab title")
out = replace_one(out, '<div class="th17-h"><b>Open a tool</b><span>Drag the edge to resize. It snaps.</span></div>', "", "launcher prose")

# ---------- round eighteen goes in after round seventeen at each seam ----------
out = replace_one(out, "const NB = (() => {", "const LOGOS18 = " + json.dumps(LOGOS) + ";\n" + parts["GLOBAL"] + "const NB = (() => {", "globals")
out = replace_one(out, "function roomHtml() {", parts["NB"] + "function roomHtml() {", "nb modules")
out = replace_one(out, "return { ...R16X, ...R17X, roomHtml,", "return { ...R16X, ...R17X, ...R18X, roomHtml,", "exports")
m = re.search(r"\n  function busy17\(el, verb, fn\) \{[^\n]*\n", out)
assert m, "boot anchor"
out = out[:m.end()] + parts["BOOT"] + out[m.end():]
out = replace_one(out, "    /* round seventeen */\n    if (d.avStyle)", parts["CLICK"] + "    /* round seventeen */\n    if (d.avStyle)", "click handlers")
out = replace_one(out, "  /* round seventeen: more surfaces for the brand book's live frames */", parts["SCENE"] + "  /* round seventeen: more surfaces for the brand book's live frames */", "scenes")

# ---------- the kit's spinner table ----------
out = sub_one(out, r"const sp = \[\['ring', 'work'.*?\]\];", "const sp = [['ring', 'work', 'A thread is running'], ['dots', 'wait', 'Waits on agents or a command'], ['braille', 'cmd', 'A command is printing'], ['wave', 'think', 'Thinks'], ['dots', 'search', 'Searches'], ['arc', 'arc', 'A control is busy for a moment'], ['needs', 'needs', 'Waits on you: still, in violet'], ['rest', 'queued', 'Queued: still'], ['done', 'done', 'Done'], ['failed', 'failed', 'Failed']];", "kit spinners")

# ---------- Study: round eighteen ----------
out = sub_one(out, r"<h1>Round seventeen</h1><p>.*?</p>", "<h1>Round eighteen</h1><p>Round seventeen, answered, and locked for the GPUI port: the composer and picker after Grok Build, Claude's effort slider, fine dithered spheres for people and geometric open-bot-avatar silhouettes for Pilots, a thread list that says Working or Waiting, Tools without prose, working menus, and Command Center, Customize and Settings with real logos and cards.</p>", "study heading")
out = sub_one(out, r"const SAID = \[.*?\n\];\n", r"""const SAID = [
  ['1. The composer and the picker', 'A round plus, one model pill, a mic and a round send. The picker is favourites first; starred models come first, most used on top; clicking a model slides its effort slider open under the list and remembers it, More Models opens the rest.', () => NB.composer({ model: 'Opus 5.5', eff: 'High' })],
  ['2. Effort, after Claude', 'A squared track with dot stops and a tall rectangular thumb, like a fader, Faster on the left, Smarter on the right. The fill follows the thumb; Ultracode runs gray into violet in fine pixels.', null],
  ['3. People and Pilots', 'People wear dithered 3D spheres lit from the upper left, one cell per pixel. Pilots wear open-bot-avatar silhouettes in ten pure geometric shapes, flat colour with two eyes, never dither, and say which model and effort they run on.', null],
  ['4. Rows and agents', 'A running thread reads Working with the ring, or Waiting with the dots, then its clock; its title never shimmers and nothing loads along the top. Idle, paused and failed titles dim. A running subagent wears a ring, square or circle and its name shimmers; opening one shows its conversation, prompt first, with its own composer. Waiting is dots.', () => `<div class="said-rows">${['t1', 't12', 't4', 't2'].map((id) => NB.row(byId(id), 't1')).join('')}</div>`],
  ['5. Tools', 'Tabs, a plus that searches what to open, plain cards and a Running strip. The edge still snaps.', null],
  ['6. Menus and rooms', 'The Nova menu, the plus and Ctrl K all open. #engineering has people and Pilots together, and a Pilot sets up GitHub and Gmail right in the chat.', null],
  ['7. Command Center, Customize, Settings', 'Cleaner cards, machines that unfold with notify and schedule, memory rows with hits and outcome that edit in place, audit rows that fold open in place, real logos and violet Connect buttons, and a 980 by 680 Settings sheet with Search Settings and grouped cards.', null],
];
""", "study said")
out = out.replace("Round seventeen", "Round eighteen")

# ---------- stylesheet last ----------
style_close = out.rfind("</style>")
assert style_close != -1
out = out[:style_close] + "\n" + CSS + "\n" + out[style_close:]

for bad, why in [("\u00b7", "middle dot"), ("Open a tool", "helper prose in Tools"), ("Drag the edge", "helper prose in Tools")]:
    assert bad not in out, f"{why} still in round-18.html"

dest = ROOT / "round-18.html"
dest.write_bytes(out.encode("utf-8"))
print(f"Wrote {dest} ({len(out)} bytes)")
