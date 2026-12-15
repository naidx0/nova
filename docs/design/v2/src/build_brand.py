#!/usr/bin/env python3
"""Build docs/design/v2/brand-book.html and the mark's derived files from one source.

The only geometry is brand/orbital-aperture.svg (viewBox 0 0 100 100, polygons, currentColor). Everything else
(the book, the tiles, the favicon) is generated from it, so there is never a second mark to drift.
"""
import json
import re
from pathlib import Path

V2 = Path(__file__).resolve().parent.parent
BRAND = V2 / "brand"
SRC = V2 / "src" / "brand-book.src.html"
R12 = V2 / "src" / "base17.html"  # the frozen round 17; its ICONS hold every glyph the book shows

mark_file = (BRAND / "orbital-aperture.svg").read_text(encoding="utf-8")
inner = re.search(r"<svg[^>]*>(.*)</svg>", mark_file, re.S).group(1).strip()
polys = re.findall(r"<polygon[^>]*/>", inner)
assert polys and len(re.findall(r"<(?!polygon)\w", inner)) == 0, "mark must be polygons only"

# Phosphor Regular, the subset the book shows, taken from the app's own set
r12 = R12.read_text(encoding="utf-8")
i = r12.find("const ICONS=") + len("const ICONS=")
icons_all, _ = json.JSONDecoder().raw_decode(r12[i:])
WANT = "code chat cc artifact search settings preview changes folder terminal browser plan sidechat traces laptop monitor server branch pr worktree sliders new alert checkc check x pause play clock shieldc sun moon download plus send archive info minus mic key computer bot keyboard".split()
missing = [k for k in WANT if k not in icons_all]
assert not missing, f"icons missing: {missing}"
icons = {k: icons_all[k] for k in WANT}
# Phosphor Regular glyphs the round-12 set lacks (Needs-you candidates, computers, errors), vendored once
extra = json.loads((V2 / "src" / "phosphor_extra.json").read_text(encoding="utf-8"))
extra.pop("_source")
icons.update(extra)

# geometry the blueprint draws, measured from the polygons
pts = [tuple(map(float, xy.split(","))) for p in polys for xy in re.search(r'points="([^"]+)"', p).group(1).split()]
R = max(((x - 50) ** 2 + (y - 50) ** 2) ** 0.5 for x, y in pts)
CORE = min(((x - 50) ** 2 + (y - 50) ** 2) ** 0.5 for x, y in pts)
TIPS = sorted({(x, y) for x, y in pts if ((x - 50) ** 2 + (y - 50) ** 2) ** 0.5 > R - 0.5})


def tile(bg: str, fg: str, line: str) -> str:
    # 1024 app tile: 23% corner, the flat icon with nothing around the mark; drawn at 94% of the tile, centred
    s, m = 1024, 1024 * 0.94
    o = (s - m) / 2
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {s} {s}" width="{s}" height="{s}">'
        f'<rect width="{s}" height="{s}" rx="{s * 0.23:.0f}" fill="{bg}"/>'
        f'<rect x=".5" y=".5" width="{s - 1}" height="{s - 1}" rx="{s * 0.23 - .5:.1f}" fill="none" stroke="{line}"/>'
        f'<g transform="translate({o:.2f} {o:.2f}) scale({m / 100:.4f})" fill="{fg}">{inner}</g></svg>\n'
    )


def dock(bg: str, fg: str, line: str, guide: str) -> str:
    # 1024 dock tile: circle and rays only, mark at 80% of the tile; guides are measured from the file
    s, m = 1024, 1024 * 0.80
    o, k = (s - m) / 2, m / 100
    X = lambda v: o + v * k  # noqa: E731
    dia = " ".join(f"{X(x):.1f},{X(y):.1f}" for x, y in [(50, 50 - CORE), (50 + CORE, 50), (50, 50 + CORE), (50 - CORE, 50)])
    g = (
        f'<g fill="none" stroke="{guide}" stroke-width="5">'
        f'<circle cx="512" cy="512" r="{R * k:.1f}"/><circle cx="512" cy="512" r="{CORE * k:.1f}"/>'
        f'<path d="M96 512H928M512 96V928M200 200L824 824M824 200L200 824"/>'
        f'<polygon points="{dia}" stroke-dasharray="16 12"/></g>'
        + "".join(f'<circle cx="{X(x):.1f}" cy="{X(y):.1f}" r="11" fill="{bg}" stroke="{guide}" stroke-width="5"/>' for x, y in TIPS)
    )
    assert "<rect" not in g, "construction guides are circle and rays only"
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {s} {s}" width="{s}" height="{s}">'
        f'<rect width="{s}" height="{s}" rx="{s * 0.23:.0f}" fill="{bg}"/>{g}'
        f'<rect x="2" y="2" width="{s - 4}" height="{s - 4}" rx="{s * 0.23 - 2:.1f}" fill="none" stroke="{line}" stroke-width="4"/>'
        f'<g transform="translate({o:.2f} {o:.2f}) scale({k:.4f})" fill="{fg}">{inner}</g></svg>\n'
    )


def avatar(bg: str, fg: str, guide: str) -> str:
    # 800 social avatar: platforms crop it to a circle, so the mark sits at 80% with the outer guide circle and the cross
    s, m = 800, 800 * 0.80
    o, k = (s - m) / 2, m / 100
    return (
        f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 {s} {s}" width="{s}" height="{s}">'
        f'<rect width="{s}" height="{s}" fill="{bg}"/>'
        f'<circle cx="400" cy="400" r="{R * k:.1f}" fill="none" stroke="{guide}" stroke-width="2"/>'
        f'<path d="M40 400H760M400 40V760" stroke="{guide}" stroke-width="2"/>'
        f'<g transform="translate({o:.2f} {o:.2f}) scale({k:.4f})" fill="{fg}">{inner}</g></svg>\n'
    )


DOCK_D = dock("#141414", "#F5F5F5", "rgba(255,255,255,.14)", "rgba(245,245,245,.26)")
DOCK_L = dock("#FFFFFF", "#141414", "rgba(0,0,0,.10)", "rgba(20,20,20,.22)")
(BRAND / "orbital-aperture-dock-dark.svg").write_text(DOCK_D, encoding="utf-8")
(BRAND / "orbital-aperture-dock-light.svg").write_text(DOCK_L, encoding="utf-8")
(BRAND / "avatar-dark.svg").write_text(avatar("#141414", "#F5F5F5", "rgba(245,245,245,.14)"), encoding="utf-8")
(BRAND / "avatar-light.svg").write_text(avatar("#FFFFFF", "#141414", "rgba(20,20,20,.12)"), encoding="utf-8")
(BRAND / "orbital-aperture-tile-dark.svg").write_text(tile("#141414", "#F5F5F5", "rgba(255,255,255,.10)"), encoding="utf-8")
(BRAND / "orbital-aperture-tile-light.svg").write_text(tile("#FFFFFF", "#141414", "rgba(0,0,0,.08)"), encoding="utf-8")
(BRAND / "favicon.svg").write_text(
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 100 100"><style>g{fill:#141414}'
    "@media (prefers-color-scheme: dark){g{fill:#F5F5F5}}</style>"
    f"<g>{inner}</g></svg>\n",
    encoding="utf-8",
)

FILES = [
    ["orbital-aperture.svg", "Canonical mark, currentColor", "d"],
    ["orbital-aperture-tile-dark.svg", "App tile, dark, 1024", "d"],
    ["orbital-aperture-tile-light.svg", "App tile, light, 1024", "l"],
    ["orbital-aperture-dock-dark.svg", "Dock tile, blueprint, dark, 1024", "d"],
    ["orbital-aperture-dock-light.svg", "Dock tile, blueprint, light, 1024", "l"],
    ["favicon.svg", "Favicon, follows the system theme", "d"],
    ["avatar-dark.svg", "Social avatar, dark, 800", "d"],
    ["avatar-light.svg", "Social avatar, light, 800", "l"],
]
for png, desc, kind in [
    ("orbital-aperture-master.png", "Nano Banana Pro master the SVG is traced from", "d"),
    ("orbital-aperture-tile-dark.png", "App tile, dark, 1024 PNG", "d"),
    ("orbital-aperture-tile-light.png", "App tile, light, 1024 PNG", "l"),
]:
    if (BRAND / png).exists():
        FILES.append([png, desc, kind])

out = SRC.read_text(encoding="utf-8")
has_master = (BRAND / "orbital-aperture-master.png").exists()
INTERIM = "" if has_master else (
    '<p class="interim"><span data-icon="info" style="--s:14px"></span><span>Interim geometry: the round-12 Kit mark, '
    "symmetry fixed. The Nano Banana Pro master is not generated yet; when it is, trace_mark.py replaces this file and "
    "every size below updates with it.</span></p>"
)
out = out.replace("{{INTERIM}}", INTERIM)
inner_of = lambda svg: re.search(r"<svg[^>]*>(.*)</svg>", svg, re.S).group(1)  # noqa: E731
out = out.replace("{{DOCK_DARK}}", inner_of(DOCK_D)).replace("{{DOCK_LIGHT}}", inner_of(DOCK_L))
out = out.replace("{{MARK}}", inner).replace("{{ICONS}}", json.dumps(icons)).replace("{{FILES}}", json.dumps(FILES))
assert "{{" not in out, "unfilled placeholder"
assert "\u00b7" not in out, "Middle dot (U+00B7) found in brand-book.html"
assert "uns out" not in out, "'Runs out' copy is still in brand-book.html"
assert "PLOGO" not in out and "provLogo" not in out, "provider stand-in marks are still in brand-book.html"
assert "Queued 2nd" not in out, "Queued 2nd is still in brand-book.html"
assert 'class="efx"' not in out and "signal-bar" not in out, "effort bars are still in brand-book.html"
assert '<rect class="gd"' not in out, "square guide is still in the brand book"
assert "['hand'" not in out, "Hand is still a Needs-you candidate"
for k in ("bars", "square"):
    assert f"['{k}', '" not in out and f"k === '{k}'" not in out, f"the {k} spinner is still in the brand book (one meaning each: ring, braille, wave, dots, arc)"
assert "round-18.html?scene=" in out and "round-17.html" not in out, "the kit must frame round 18"
(V2 / "brand-book.html").write_bytes(out.encode("utf-8"))
print(f"brand-book.html {len(out)} bytes, {len(polys)} polygons, {len(icons)} icons, {len(FILES)} files")
