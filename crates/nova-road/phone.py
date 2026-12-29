"""Build the static phone page. The output has no server or user configuration. `--page`: with the engine of the last build."""
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys

here = Path(__file__).resolve().parent
target = Path(os.environ.get("CARGO_TARGET_DIR", "target")).resolve()
arch = "wasm32-unknown-unknown"
# Apple's system compiler may not include the wasm target needed by ring.
llvm = Path("/opt/homebrew/opt/llvm/bin")
if (llvm / "clang").is_file():
    os.environ.setdefault("CC_wasm32_unknown_unknown", str(llvm / "clang"))
    os.environ.setdefault("AR_wasm32_unknown_unknown", str(llvm / "llvm-ar"))
out = target / "road-web"
if "--page" not in sys.argv:
    subprocess.run(["cargo", "rustc", "--locked", "-p", "nova-road", "--lib", "--crate-type", "cdylib",
                    "--target", arch, "--profile", "phone", "--no-default-features"], check=True)
    wasm = target / arch / "phone/nova_road.wasm"
    subprocess.run(["wasm-bindgen", "--target", "web", "--no-typescript", "--remove-name-section", "--out-dir", out / "pkg", wasm], check=True)
repo = here.parent.parent
web = here / "web"
files = ["pkg/nova_road.js", "pkg/nova_road_bg.wasm", "dots.mjs"]


def copy(source, name):
    (out / name).parent.mkdir(exist_ok=True)
    shutil.copyfile(source, out / name)
    files.append(name)


def bare(words):
    """Comments are for who reads the source. A phone loads what counts."""
    return re.sub(r"(?m)^[ \t]*(//.*|/\*[^*]*(?:\*(?!/)[^*]*)*\*/)[ \t]*\n", "", words)


for source in web.iterdir():
    if source.suffix in (".html", ".css", ".mjs", ".webmanifest", ".svg"):
        copy(source, source.name)
    if source.suffix in (".css", ".mjs") or source.name == "index.html":
        # Neither are the spaces before a line for a phone. No text in there goes over several lines.
        words = re.sub(r"\n\s+", "\n", bare(source.read_text(encoding="utf-8")))
        if source.suffix == ".css":
            words = words.replace(" {", "{").replace(";}", "}")
        (out / source.name).write_text(words, encoding="utf-8", newline="\n")
# The same font as in the window, only packed: fontTools with flavor "woff2".
copy(repo / "assets/fonts/Geist.woff2", "Geist.woff2")
copy(repo / "assets/nova.png", "nova.png")
style = (web / "style.css").read_text(encoding="utf-8")
for icon in sorted(set(re.findall(r"url\((icons/[a-z0-9.-]+\.svg)\)", style))):
    name = Path(icon).name
    kit = "material" if name.endswith("-sharp.svg") else "carbon"
    drawings = [repo / "window/icons/own" / name, repo / "assets" / icon, repo / "window/icons" / kit / name]
    copy(next(it for it in drawings if it.is_file()), icon)
drawings = ["third/mark.js", "third/icons.js"]
dots = "\n".join((repo / "docs/ideas" / source).read_text(encoding="utf-8") for source in drawings)
own = repo / "window/icons/own"
who = [it.read_text(encoding="utf-8").strip() for it in [own / "cell.svg", *sorted((own / "who").iterdir())]]
inks = re.findall(r"--helper-\d: (#\w+)", (repo / "window/src/tokens.css").read_text(encoding="utf-8"))
signs = f"const CELL = {json.dumps(who[0])}, WHO = {json.dumps(who[1:])}, INKS = {json.dumps(inks)}"
(out / "dots.mjs").write_text(bare(dots) + f"\n{signs}\nexport {{CELL, ICONS, INKS, WHO, mark}}\n", encoding="utf-8")

# Include only files made by this build. The static site can live at any path.
service = (web / "sw.js").read_bytes()
names = json.dumps(sorted(files)).encode()
version = hashlib.sha256(service + names)
for name in sorted(files):
    version.update(hashlib.sha256((out / name).read_bytes()).digest())
header = b'const files = ' + names + b'\nconst version = "' + version.hexdigest().encode() + b'"\n'
(out / "sw.js").write_bytes(header + service)
print("Built", out, "with", (out / "pkg/nova_road_bg.wasm").stat().st_size, "bytes of WebAssembly")
