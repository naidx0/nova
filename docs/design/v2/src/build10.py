#!/usr/bin/env python3
"""Build docs/design/v2/round-10.html cleanly from round-9.html + Round 10 deltas.

Preserves the exact inlined Geist/Geist Mono base64 fonts and Phosphor SVGs from round-9.html
while applying Round 10 fixes:
- T3-spaced thread list + color-coded state cards
- Way wider conversation & composer (920px, 76px textarea) and NO right Overview sidebar by default
- Workspace Messages strictly People-only (zero Pilots in Messages)
- Fixed Activity chronological order
- Fixed 4 Round 9 visual bugs (viewport clipping, Plan step flex, needs spinner sky, xAI meter label)
- Fresh geometric Orbital Aperture brand mark (replacing the old eyes mark)
"""
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parent.parent
R9 = (ROOT / "round-9.html").read_text(encoding="utf-8")
APP10_CSS = (ROOT / "src" / "app10.css").read_text(encoding="utf-8")

# Clean geometric Orbital Aperture SVG mark (no eyes)
ORBITAL_APERTURE_SVG = (
    '<svg class="x-oa" viewBox="0 0 32 32" width="22" height="22" fill="none" aria-hidden="true">'
    '<g fill="currentColor">'
    '<polygon points="16,2 20.5,8.5 14.5,9.5"/>'
    '<polygon points="25.9,6.1 24.4,13.6 19.8,10.2"/>'
    '<polygon points="30,16 23.5,20.5 22.5,14.5"/>'
    '<polygon points="25.9,25.9 18.4,24.4 21.8,19.8"/>'
    '<polygon points="16,30 11.5,23.5 17.5,22.5"/>'
    '<polygon points="6.1,25.9 7.6,18.4 12.2,21.8"/>'
    '<polygon points="2,16 8.5,11.5 9.5,17.5"/>'
    '<polygon points="6.1,6.1 13.6,7.6 10.2,12.2"/>'
    '</g></svg>'
)

out = R9

# 1. Update page title, default dark mode & app view, and top header lockup
out = out.replace(
    '<html lang="en" data-mode="light" data-page="study">',
    '<html lang="en" data-mode="dark" data-page="app">',
    1,
)
out = out.replace("<title>Nova v2, round nine</title>", "<title>nova v2, round ten</title>", 1)
out = out.replace(
    '<div class="x-id"><span id="x-id-tile"></span><span class="x-name">Nova v2</span><span class="x-sub">Round nine</span></div>',
    f'<div class="x-id">{ORBITAL_APERTURE_SVG}<span class="x-name">nova</span><span class="x-sub">Round ten</span></div>',
    1,
)

# 2. Inject app10.css right before the closing </style> of the main stylesheet
style_close = out.rfind("</style>")
assert style_close != -1, "Missing closing </style>"
out = out[:style_close] + "\n" + APP10_CSS + "\n" + out[style_close:]

# 3. Default S.ov = false (no right Overview sidebar in threads by default)
assert "alerts: 80, ov: true," in out, "Missing S.ov default"
out = out.replace("alerts: 80, ov: true,", "alerts: 80, ov: false,", 1)

# 4. Upgrade live thread card metadata with T3 project color dot + inline diffstat
old_meta = (
    "const meta = t.s === 'needs' ? `<span class=\"ar-ask\">${esc(t.ask.t)}</span>` "
    ": t.s === 'failed' ? `<span class=\"ar-ask\">${esc(t.err)}</span>` "
    ": `<span>${PROJ[t.repo].n}</span><span>${t.s === 'queued' ? `Waits for ${MACHINES[t.m].n}` : MACHINES[t.m].n}</span>"
    "${n ? `<span>${n} agents</span>` : ''}${t.pr ? `<span class=\"sp\"></span><span>#${t.pr}</span>` : ''}`;"
)
new_meta = (
    "const repoTag = `<span class=\"pdot\" style=\"--c:${PROJ[t.repo].c}\"></span><span>${PROJ[t.repo].n}</span>`;"
    "const meta = t.s === 'needs' ? `${repoTag}<span class=\"ar-ask\">${esc(t.ask.t)}</span>` "
    ": t.s === 'failed' ? `${repoTag}<span class=\"ar-ask\">${esc(t.err)}</span>` "
    ": `${repoTag}<span>${t.s === 'queued' ? `Waits for ${MACHINES[t.m].n}` : MACHINES[t.m].n}</span>"
    "${t.add ? ds(t.add, t.del) : ''}${n ? `<span>${n} agents</span>` : ''}${t.pr ? `<span class=\"sp\"></span><span>#${t.pr}</span>` : ''}`;"
)
assert old_meta in out, "Missing live row meta template"
out = out.replace(old_meta, new_meta, 1)

# 5. Workspace Messages: People ONLY (strictly exclude Pilots from DMS!)
old_work = (
    "function workList0(cur) {\n"
    "  if (!S.team) return `<div class=\"grp\"><div class=\"grp-h\"><b>Messages</b></div>${DMS.filter((d) => CAST[d.k]).map((d) => wRow('dm:' + d.k, face(d.k, 30), d.k, d.last, d.at, d.u, cur)).join('')}</div>`;\n"
    "  return `<div class=\"grp\"><div class=\"grp-h\"><b>Channels</b><button type=\"button\" class=\"ib xs grp-a\" data-toast=\"New channel\" aria-label=\"New channel\">${ic('plus', 14)}</button></div>${CHANNELS.map((c) => wRow('chan:' + c.id, `<span class=\"hs\">${ic('hash', 16)}</span>`, c.n, c.last, c.at, c.u, cur)).join('')}</div><div class=\"grp\"><div class=\"grp-h\"><b>Messages</b><button type=\"button\" class=\"ib xs grp-a\" data-toast=\"New message\" aria-label=\"New message\">${ic('plus', 14)}</button></div>${DMS.map((d) => wRow('dm:' + d.k, face(d.k, 30), nameOf(d.k), d.last, d.at, d.u, cur)).join('')}</div>`;\n"
    "}"
)
new_work = (
    "function workList0(cur) {\n"
    "  const peopleDms = DMS.filter((d) => !CAST[d.k]);\n"
    "  if (!S.team) return `<div class=\"grp\"><div class=\"grp-h\"><b>People</b></div>${peopleDms.map((d) => wRow('dm:' + d.k, person(d.k, 30), nameOf(d.k), d.last, d.at, d.u, cur)).join('')}</div>`;\n"
    "  return `<div class=\"grp\"><div class=\"grp-h\"><b>Channels</b><button type=\"button\" class=\"ib xs grp-a\" data-toast=\"New channel\" aria-label=\"New channel\">${ic('plus', 14)}</button></div>${CHANNELS.map((c) => wRow('chan:' + c.id, `<span class=\"hs\">${ic('hash', 16)}</span>`, c.n, c.last, c.at, c.u, cur)).join('')}</div><div class=\"grp\"><div class=\"grp-h\"><b>Messages</b><button type=\"button\" class=\"ib xs grp-a\" data-toast=\"New message\" aria-label=\"New message\">${ic('plus', 14)}</button></div>${peopleDms.map((d) => wRow('dm:' + d.k, person(d.k, 30), nameOf(d.k), d.last, d.at, d.u, cur)).join('')}</div>`;\n"
    "}"
)
assert old_work in out, "Missing workList0"
out = out.replace(old_work, new_work, 1)

# 6. Fix chronological order in ACTIVITY (2:19 pm above 2:11 pm)
old_act = "const ACTIVITY = [['Writer', 'finished the launch plan', '2:21 pm', 'art_01JF8Z3KQ4'], ['Scout', 'is benchmarking the relay on linux-01', '2:11 pm', 't4'], ['Shipper', 'needs you to approve a push', '2:09 pm', 't2'], ['maya', 'joined Stage tabs keyed by ArtifactId', '2:08 pm', 't1'], ['Reviewer', 'found a flaky snapshot on Windows', '2:19 pm', 't11'], ['Maker', 'is at 82% of its budget', '1:58 pm', 't3'], ['Writer', 'started the hero copy', '1:40 pm', 't5']];"
new_act = "const ACTIVITY = [['Writer', 'finished the launch plan', '2:21 pm', 'art_01JF8Z3KQ4'], ['Reviewer', 'found a flaky snapshot on Windows', '2:19 pm', 't11'], ['Scout', 'is benchmarking the relay on linux-01', '2:11 pm', 't4'], ['Shipper', 'needs you to approve a push', '2:09 pm', 't2'], ['maya', 'joined Stage tabs keyed by ArtifactId', '2:08 pm', 't1'], ['Maker', 'is at 82% of its budget', '1:58 pm', 't3'], ['Writer', 'started the hero copy', '1:40 pm', 't5']];"
assert old_act in out, "Missing ACTIVITY array"
out = out.replace(old_act, new_act, 1)

# 7. Add quiet inline thread metadata in titlebar so key info stays visible with Overview off
old_tb = "if (v === 'agent') { const t = byId(app.dataset.cur); crumb = `<span class=\"tb-p\">${PROJ[t.repo].n}</span><span class=\"tb-s\">/</span><b class=\"tb-n\" data-rename=\"${t.id}\" title=\"Double-click to rename\">${esc(t.t)}</b>`; }"
new_tb = (
    "if (v === 'agent') { const t = byId(app.dataset.cur); "
    "const meta = `<span class=\"tb-meta\"><button type=\"button\" data-pick=\"where\">${mach(t.m, 13)}${MACHINES[t.m].n}</button>"
    "<button type=\"button\" data-go=\"changes\">${ic('branch', 13)}${t.b}${t.add ? ds(t.add, t.del) : ''}</button>"
    "${t.pr ? `<button type=\"button\" data-toast=\"Opens pull request ${t.pr}\">${ic('pr', 13)}#${t.pr}</button>` : ''}</span>`; "
    "crumb = `<span class=\"tb-p\">${PROJ[t.repo].n}</span><span class=\"tb-s\">/</span><b class=\"tb-n\" data-rename=\"${t.id}\" title=\"Double-click to rename\">${esc(t.t)}</b>${meta}`; }"
)
assert old_tb in out, "Missing titlebar agent crumb"
out = out.replace(old_tb, new_tb, 1)

# 8. Update default hash boot to open App in Dark mode unless hash specifies otherwise, and don't inject old eyes tile
old_tile = "$('#x-id-tile').innerHTML = pf('Nova', 22);"
assert old_tile in out, "Missing old Nova eyes tile line"
out = out.replace(old_tile, "// Round 10 uses the geometric Orbital Aperture mark in the header.", 1)

old_hash = "const [p, m] = (location.hash.slice(1) || 'study/light').split('/');"
if old_hash in out:
    out = out.replace(old_hash, "const [p, m] = (location.hash.slice(1) || 'app/dark').split('/');", 1)

# 9. Update Study heading to Round ten
out = out.replace("<h1>Round nine</h1><p>Nine notes from round nine and what changed.</p>", "<h1>Round ten</h1><p>T3-spaced thread cards, wide focused chat with no right sidebar, people-only Messages, Orbital Aperture mark, and layout bug fixes.</p>", 1)

# Guard: zero middle dots (U+00B7)
assert "\u00b7" not in out, "Forbidden middle dot (U+00B7) found in round-10.html!"

dest = ROOT / "round-10.html"
dest.write_text(out, encoding="utf-8")
print(f"Wrote {dest} ({len(out)} bytes)")
