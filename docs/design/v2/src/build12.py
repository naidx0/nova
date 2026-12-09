#!/usr/bin/env python3
"""Build docs/design/v2/round-12.html from round-11.html plus src/app12.css.

Round eleven stays as built so the two can be compared. Every change here answers a defect found by
auditing round eleven against DESIGN.md (contrast scan, computed-style probes, screenshots light and dark):

- Overview: the tools card heading lost its stray Sky label; the card heading's default h4 margin is gone (CSS);
  the overview redraws when the panel opens or closes, so open tools are marked; it hides while the panel is open.
- Model picker: effort is a segmented track with the provider's level names.
- View menu: every row lines up (no icons in one group and not the others).
- Command Center threads table: a thread with no elapsed time shows a blank, not "0s".
- People colours pass 4.5:1 under white initials.
- Titles read round twelve.
"""
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
R11 = (ROOT / "round-11.html").read_text(encoding="utf-8")
APP12_CSS = (ROOT / "src" / "app12.css").read_text(encoding="utf-8")


def replace_one(src: str, old: str, new: str, label: str) -> str:
    assert src.count(old) == 1, f"Expected exactly one match ({label}), found {src.count(old)}"
    return src.replace(old, new, 1)


out = R11

# Titles
out = replace_one(
    out,
    "<h1>Round eleven</h1><p>Round 8 cleanliness restored, T3-customizable borderless threads, inline Tools in the native floating Overview (no modal pop-up), Traces waterfall, clean Command Center, and the pixel-exact Orbital Aperture mark.</p>",
    "<h1>Round twelve</h1><p>Round eleven audited against DESIGN.md and fixed: contrast on every surface in both themes, provider colours, the overview beside the panel, keycaps in Geist, concentric corners, a segmented effort track and a centred new-thread cockpit.</p>",
    "study heading",
)
out = out.replace("Round eleven", "Round twelve").replace("round eleven", "round twelve")

# Overview tools card: the active tool is marked on its own button (Sky wash and dot); no Sky label in the heading
out = replace_one(
    out,
    "const toolsCard = card('tools', 'Tools', toolsBody, t.s === 'working' && toolOf(t.act) ? `<span class=\"lnk\" style=\"opacity:1;color:var(--sky)\">${toolOf(t.act)[1]}</span>` : '');",
    "const toolsCard = card('tools', 'Tools', toolsBody);",
    "tools card heading",
)

# Overview redraws whenever the panel opens or closes, so the tools card marks what is open
out = replace_one(
    out,
    "const titleSync = (app) => { const b = $('[data-tools]', app); if (b) b.setAttribute('aria-pressed', String(app.dataset.panelOn === 'on')); };",
    "const titleSync = (app) => { const b = $('[data-tools]', app); if (b) b.setAttribute('aria-pressed', String(app.dataset.panelOn === 'on')); ovDraw(app); };",
    "titleSync redraws overview",
)

# Model picker effort: segmented, each segment names its level
out = replace_one(
    out,
    "aria-label=\"${x} effort\" class=\"${i <= j ? 'on' : ''}\"><i></i></button>",
    "aria-label=\"${x} effort\" class=\"${i <= j ? 'on' : ''}\">${x === 'Extra high' ? 'X-high' : x}</button>",
    "effort segments",
)

# View menu: one column of text with a check, in every group
for icon, label in [
    ("ic('layers', 16)", "'Second line'"),
    ("ic('changes', 16)", "'Diffstats (+add -del)'"),
    ("ic('computer', 16)", "'Computer & PR'"),
    ("ic('history', 16)", "'Expand settled'"),
    ("ic('list', 16)", "'Compact rows'"),
]:
    out = replace_one(out, f"{icon}, {label}", f"'', {label}", f"view menu {label}")

# Threads table: blank time for threads that never started
out = replace_one(
    out,
    "${t.s === 'queued' ? '' : fmtEl(t.el || 0)}",
    "${t.s === 'queued' || !t.el ? '' : fmtEl(t.el)}",
    "threads table time",
)

# Workspace details: Pilots called in are routed with @name, never opened as a direct message (Messages are people only)
out = replace_one(
    out,
    "`<button type=\"button\" class=\"dt-r dt-o\" data-open-chat=\"dm:${p}\">${face(p, 20)}<span class=\"dt-l\">${p}</span><i>${CAST[p].job}</i></button>`",
    "`<button type=\"button\" class=\"dt-r dt-o\" data-route=\"${p}\" data-tip=\"Call ${p} in with @${p}\">${face(p, 20)}<span class=\"dt-l\">${p}</span><i>${CAST[p].job}</i></button>`",
    "details pilots route",
)

# People colours with white initials at 4.5:1 or better
out = replace_one(out, "maya: { n: 'Maya Chen', c: '#d6409f' }", "maya: { n: 'Maya Chen', c: '#b8338a' }", "maya colour")
out = replace_one(out, "priya: { n: 'Priya Rao', c: '#c78a1a' }", "priya: { n: 'Priya Rao', c: '#9a6700' }", "priya colour")

# Stylesheet last, so its fixes win
style_close = out.rfind("</style>")
assert style_close != -1, "Missing </style>"
out = out[:style_close] + "\n" + APP12_CSS + "\n" + out[style_close:]

assert "\u00b7" not in out, "Middle dot (U+00B7) found in round-12.html"

dest = ROOT / "round-12.html"
dest.write_bytes(out.encode("utf-8"))
print(f"Wrote {dest} ({len(out)} bytes)")
