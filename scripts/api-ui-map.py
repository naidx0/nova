#!/usr/bin/env python3
"""Which app API methods the native UI calls, by screen area.

Reads: every `pub fn` / `pub async fn` of an `impl Api {` block under crates/seq-shell/src (the same list the
crate's own test checks against docs/redesign/SHELL-API.md), the area each has in that doc's table, and every
native/**/*.rs file outside tests (a file's inline `#[cfg(test)] mod x {` and what follows it are cut).
A method counts as called when `.name(` or `Api::name(` appears there.

Proves: a call exists in UI code. It does not prove the control works in the running app, and it does not see a
screen that reaches the same feature another way (Memory goes through `memapi::call`, Skills and Rules read the
core directly).

Usage: python3 scripts/api-ui-map.py [--all]     (--all also lists the areas with nothing missing)
"""
import glob, os, re, sys

root = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
names = []
for f in sorted(glob.glob(root + "/crates/seq-shell/src/**/*.rs", recursive=True)):
    inside = False
    for line in open(f, encoding="utf-8").read().splitlines():
        if line.startswith("impl Api {"):
            inside = True
        elif line.startswith("}"):
            inside = False
        elif inside:
            m = re.match(r"    pub (?:async )?fn ([a-z0-9_]+)", line)
            if m and m.group(1) not in names:
                names.append(m.group(1))

doc = open(root + "/docs/redesign/SHELL-API.md", encoding="utf-8").read()
table = doc[doc.index("## Methods by screen area"):doc.index("## Pilot thread tools")]
area_of, order = {}, []
for line in table.splitlines():
    if not line.startswith("| ") or line.startswith("| Area") or line.startswith("|---"):
        continue
    cells = line.split("|")
    area = cells[1].strip()
    for n in re.findall(r"`([a-z0-9_]+)`", cells[2]):
        if n in names and n not in area_of:
            area_of[n] = area
            if area not in order:
                order.append(area)
for n in names:
    if n not in area_of:
        area_of[n] = "(not in the doc's table)"
        if area_of[n] not in order:
            order.append(area_of[n])

ui = ""
for f in glob.glob(root + "/native/**/*.rs", recursive=True):
    b = os.path.basename(f)
    if "/target/" in f or "/vendor/" in f or "/tests/" in f or b.startswith("tests") or b.endswith("tests.rs"):
        continue
    ui += re.split(r"#\[cfg\(test\)\]\s*\n\s*(?:pub(?:\(crate\))? )?mod \w+\s*\{", open(f, encoding="utf-8").read())[0]
called = {n for n in names if re.search(r"(?:\.|Api::)%s\(" % n, ui)}

print(f"{len(called)} of {len(names)} app API methods are called from native UI code; {len(names) - len(called)} are not.\n")
print("| Area | Called | Not called from any screen |")
print("|---|---|---|")
for a in order:
    ns = [n for n in names if area_of[n] == a]
    missing = [n for n in ns if n not in called]
    if missing or "--all" in sys.argv:
        print(f"| {a} | {len(ns) - len(missing)} of {len(ns)} | {', '.join('`%s`' % n for n in missing)} |")
