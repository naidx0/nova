"""Makes the one file that people get.

  python tools/pack.py [--out <folder>]        builds, and writes Nova.exe there (on a Mac: Nova.app and Nova.dmg, on Linux
                                               the Nova without a window for a computer like this one: it needs musl-gcc)
  python tools/pack.py --list <file>...        writes latest.txt beside all packed files: what is offered to every
                                               Nova that looks, signed with the key in NOVA_SIGN (64 letters of hex)
  python tools/pack.py --as "0.2.0" <file>     for tries: a copy of <file> that says it is 0.2.0 when it runs with
                                               NOVA_SETUP_TRY. "0.2.0 ends" and "0.2.0 no-window" fail on purpose

A program built any other way never settles down on a computer: only this one says NOVA_PACKED while it builds. It says
its version, commit, size and sum, and refuses one that names the folders of whoever built it. It
takes half an hour.
"""

import argparse, hashlib, json, os, pathlib, plistlib, re, shutil, subprocess, sys, time

HERE = pathlib.Path(__file__).resolve().parents[1]
MAC = sys.platform == "darwin"
# What a Mac knows Nova by. It stays: page sign-ins and what the person allowed hang on it.
ID = "app.trysequence.nova"
# The packed files, and for whom each is.
SYSTEMS = {"Nova-mac.zip": "macos-aarch64", "Nova.exe": "windows-x86_64",
           "nova-linux-x86_64": "linux-x86_64", "nova-linux-aarch64": "linux-aarch64"}


def run(*words, **more):
    return subprocess.run(words, cwd=HERE, check=True, **more)


def ask(*words):
    return run(*words, capture_output=True, text=True).stdout.strip()


def version():
    text = (HERE / "window/Cargo.toml").read_text(encoding="utf-8")
    return re.search(r'\[package\][^\[]*?\nversion = "([^"]+)"', text)[1]


def server():
    """Nova without a window. It brings all that it needs, so it runs on any Linux of this kind of computer."""
    # One that says another version than the list would be fetched again and again.
    engine = re.search(r'\nversion = "([^"]+)"', (HERE / "Cargo.toml").read_text(encoding="utf-8"))[1]
    if engine != version():
        sys.exit(f"The window is {version()} and the engine is {engine}.")
    system = f"{os.uname().machine}-unknown-linux-musl"
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", HERE / "target"))
    # Where the sources lay is nobody's business. The last of the two that fits counts.
    ways = [f"--remap-path-prefix={pathlib.Path.home()}=/home", f"--remap-path-prefix={HERE}=/nova"]
    cc = f"-ffile-prefix-map={pathlib.Path.home()}=/home -ffile-prefix-map={HERE}=/nova"
    run("cargo", "build", "--profile", "server", "--locked", "-p", "nova-server", "--bin", "nova", "--target", system,
        "--config", f"target.{system}.rustflags={json.dumps(ways)}", env={**os.environ, "CFLAGS": cc})
    return checked(target / system / "server" / "nova")


def build():
    target = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", HERE / "window/target"))
    # The window is a workspace of its own, with its own Rust. That one can leave out where the sources lay.
    words = ["cargo", "build", "--profile", "packed", "--locked", "-Ztrim-paths", "--config", 'profile.packed.trim-paths="all"']
    # A folder above this one can ask for code as small as can be, with what repeats taken out of every function. That costs an
    # agent that writes a tenth more instructions, and the download is no smaller for it. The last word of the two counts.
    words += ["--config", 'target.aarch64-apple-darwin.rustflags=["-Cllvm-args=--enable-machine-outliner=never"]']
    subprocess.run(words, cwd=HERE / "window", check=True, env={**os.environ, "NOVA_PACKED": "1"})
    return checked(target / "packed" / ("nova-window.exe" if os.name == "nt" else "nova-window"))


def checked(program):
    if told := tells(program.read_bytes()):
        sys.exit(f"{program} tells people about the computer it was built on: {told}")
    if words := pretends(program.read_bytes()):
        sys.exit(f"{program} holds what only pretends, for tests: {words[:9]}")
    return program


def tells(bytes_):
    """The folders of whoever built it that stand in the program, each with what follows it there. A path in a message of an
    error has their name in it."""
    small, found = bytes_.lower(), []
    for way in {it for place in (pathlib.Path.home(), HERE) for it in (str(place), place.as_posix())}:
        for how in ("utf-8", "utf-16-le"):
            at = small.find(way.lower().encode(how))
            while at >= 0 and len(found) < 20:
                found.append(bytes_[at:at + 200].decode(how, "replace").split("\0")[0])
                at = small.find(way.lower().encode(how), at + 1)
    return found


def pretends(bytes_):
    """Words of the agents, servers and stores that only pretend, as far as they stand in the program. They are behind the
    feature `pretend`, which tests have and `window` with `harness`."""
    sources = {name: (HERE / name).read_text(encoding="utf-8") for name in ask("git", "ls-files", "*.rs", "*.md").splitlines()}
    ours = [text for name, text in sources.items() if "/src/" in name and "/pretend" in name]
    # Rust's own library says the first, and a crate that reads the dates of servers the second.
    rest = "connection reset JanFebMarAprMayJunJulAugSepOctNovDec" + "".join(text for name, text in sources.items() if "/src/" in name and "/pretend" not in name)
    words = {it for text in ours for it in re.findall(r'"([^"\\{}\n]{12,})"', text) if it not in rest}
    assert len(words) > 50, "the files that only pretend have other names now"
    return sorted(it for it in words if it.encode() in bytes_)


def note(says):
    """The same bytes as `Trial::note` in crates/nova-setup/src/trial.rs."""
    return f"\nNOVA-TRIAL {says}".ljust(128).encode()


def app(program, out):
    """The folder that a Mac takes for a program."""
    it = out / "Nova.app"
    shutil.rmtree(it, ignore_errors=True)
    (it / "Contents/MacOS").mkdir(parents=True)
    (it / "Contents/Resources").mkdir()
    shutil.copy(program, it / "Contents/MacOS/Nova")
    (it / "Contents/Resources/licenses").mkdir()
    for text in [HERE / "THIRD-PARTY.md", *(HERE / "licenses").glob("*.txt"), *(HERE / "assets/fonts").glob("*-OFL.txt")]:
        shutil.copy(text, it / "Contents/Resources/licenses")
    icons = out / "Nova.iconset"
    icons.mkdir(exist_ok=True)
    for size in (16, 32, 128, 256, 512):
        for scale, end in ((1, ""), (2, "@2x")):
            run("sips", "-z", str(size * scale), str(size * scale), str(HERE / "assets/nova.png"),
                "--out", str(icons / f"icon_{size}x{size}{end}.png"), stdout=subprocess.DEVNULL)
    run("iconutil", "-c", "icns", str(icons), "-o", str(it / "Contents/Resources/Nova.icns"))
    shutil.rmtree(icons)
    with open(it / "Contents/Info.plist", "wb") as file:
        plistlib.dump({
            "CFBundleName": "Nova",
            "CFBundleDisplayName": "Nova",
            "CFBundleIdentifier": ID,
            "CFBundleExecutable": "Nova",
            "CFBundleIconFile": "Nova",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version(),
            # Of two with the same version the one with the later commit stays: `made` in crates/nova-setup.
            "CFBundleVersion": ask("git", "log", "-1", "--format=%cd", "--date=format:%y%m%d.%H%M"),
            "LSMinimumSystemVersion": "13.0",
            "NSHighResolutionCapable": True,
            # The window hears this before it starts, and has 25 MB less. `nova_first::heard` keeps it from agents.
            **({"LSEnvironment": {"MallocSpaceEfficient": "1"}} if (HERE / "crates/nova-first/src/lean.rs").exists() else {}),
            # Else the system refuses every page that is not https, in a packed program only.
            "NSAppTransportSecurity": {"NSAllowsArbitraryLoadsInWebContent": True},
            # The system shows these when a page asks, and ends a program that has no such words.
            "NSAppleEventsUsageDescription": "A command in Nova wants to use another program.",
            "NSCameraUsageDescription": "A page in Nova wants to use the camera.",
            "NSLocationUsageDescription": "A page in Nova wants to know where you are.",
            "NSMicrophoneUsageDescription": "Nova writes what you say, on this Mac alone. A page in Nova may ask for it too.",
            "NSSpeechRecognitionUsageDescription": "Nova writes what you say into its box. This Mac works it out by itself, and nothing goes out.",
            "CFBundleURLTypes": [{"CFBundleURLName": "Nova", "CFBundleURLSchemes": ["nova"]}],
        }, file)
    sign(it)
    return it


# What the system lets a program do that is signed by a known developer: all else is closed to it.
OPEN = ["com.apple.security.device.audio-input", "com.apple.security.device.camera",
        "com.apple.security.personal-information.location", "com.apple.security.automation.apple-events"]
# The words under which the keychain has what Apple's service wants to hear: `xcrun notarytool store-credentials nova`.
NOTARY = "nova"


def developer():
    """The certificate of this Mac that people's Macs know, if there is one."""
    found = re.findall(r'"(Developer ID Application: [^"]+)"', ask("security", "find-identity", "-v", "-p", "codesigning"))
    if len(set(found)) > 1:
        sys.exit(f"several certificates, and nobody said which: {found}")
    return found[0] if found else None


def sign(it):
    who = developer()
    if not who and not os.environ.get("NOVA_CLOSED"):
        # A signature that only says the parts belong together. A Mac runs nothing without one.
        # Named by its identifier and not by its bytes, or a yes for the screen would hold for one copy alone.
        return run("codesign", "--force", "--sign", "-", f'-r=designated => identifier "{ID}"', str(it))
    rights = it.parent / "rights.plist"
    rights.write_bytes(plistlib.dumps({name: True for name in OPEN}))
    # NOVA_CLOSED: for tries, as closed as with a certificate and without one.
    as_ = ["--sign", who, "--timestamp"] if who else ["--sign", "-", f'-r=designated => identifier "{ID}"']
    run("codesign", "--force", "--options", "runtime", "--entitlements", str(rights), *as_, str(it))
    rights.unlink()
    run("codesign", "--verify", "--strict", str(it))
    print("signed by", who or "nobody, and closed as if")


def approved(it):
    """Apple looks at it, and it carries the answer with it, so that a Mac without a net believes it too."""
    if not developer():
        return
    sent = it
    if it.suffix == ".app":
        sent = it.parent / "to-apple.zip"
        run("ditto", "-ck", "--keepParent", str(it), str(sent))
    else:
        run("codesign", "--force", "--sign", developer(), "--timestamp", str(it))
    words = ["xcrun", "notarytool", "submit", str(sent), "--keychain-profile", NOTARY, "--wait", "--output-format", "json"]
    said = json.loads(subprocess.run(words, capture_output=True, text=True).stdout or "{}")
    if said.get("status") != "Accepted":
        if said.get("id"):
            subprocess.run(["xcrun", "notarytool", "log", said["id"], "--keychain-profile", NOTARY])
        sys.exit(f"Apple did not accept {it.name}: {said}")
    if sent != it:
        sent.unlink()
    run("xcrun", "stapler", "staple", str(it))
    kind = ["-t", "exec"] if it.suffix == ".app" else ["-t", "open", "--context", "context:primary-signature"]
    run("spctl", "-a", "-vv", *kind, str(it))


def image(it, out):
    """One file with the app and a way to the Applications folder."""
    room = out / "image"
    shutil.rmtree(room, ignore_errors=True)
    room.mkdir()
    run("cp", "-R", str(it), str(room))
    os.symlink("/Applications", room / "Applications")
    to = out / "Nova.dmg"
    # Asked by itself how large it has to be, hdiutil overlooks what was written a moment ago.
    size = sum(it.lstat().st_size for it in room.rglob("*")) // 1_000_000 * 5 // 4 + 20
    run("hdiutil", "create", "-volname", "Nova", "-size", f"{size}m", "-srcfolder", str(room), "-format", "ULFO", "-ov", str(to),
        stdout=subprocess.DEVNULL)
    shutil.rmtree(room)
    return to


def say(file):
    bytes_ = file.read_bytes()
    changed = ask("git", "status", "--porcelain", "--untracked-files=no")
    commit = ask("git", "rev-parse", "--short", "HEAD") + (" and changes that are not committed" if changed else "")
    print(f"{file}\nversion {version()}, commit {commit}")
    print(f"{len(bytes_):,} bytes ({len(bytes_) / 1e6:.1f} MB)\nsha256 {hashlib.sha256(bytes_).hexdigest()}")


def offer(files):
    """The list that `crates/nova-setup/src/update.rs` believes, for the packed files of all systems at once. The key stays in
    the environment."""
    to, entries = files[0].parent / "latest.txt", []
    for file in files:
        bytes_ = file.read_bytes()
        entries.append({"system": SYSTEMS[file.name], "name": file.name, "size": len(bytes_),
                        "sha256": hashlib.sha256(bytes_).hexdigest()})
    to.write_bytes(signed(json.dumps({"version": version(), "made": int(time.time()), "files": entries}).encode()))
    print(to, version(), "for", ", ".join(it["system"] for it in entries))


def signed(words):
    return run("cargo", "run", "-q", "-p", "nova-setup", "--bin", "sign", input=words, capture_output=True).stdout


def main():
    words = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    words.add_argument("--out", type=pathlib.Path)
    words.add_argument("--list", dest="offer", type=pathlib.Path, nargs="+")
    words.add_argument("--as", dest="says")
    words.add_argument("file", nargs="?", type=pathlib.Path)
    it = words.parse_args()
    out = it.out or pathlib.Path(os.environ.get("CARGO_TARGET_DIR", HERE / "target")) / "people"
    out.mkdir(parents=True, exist_ok=True)
    if it.says:
        to = out / f"Nova {it.says}{it.file.suffix}"
        to.write_bytes(it.file.read_bytes() + note(it.says))
        shutil.copymode(it.file, to)
        return print(to)
    if it.offer:
        return offer(it.offer)
    if sys.platform == "linux":
        to = out / f"nova-linux-{os.uname().machine}"
        shutil.copy(server(), to)
        return say(to)
    program = build()
    if MAC:
        it = app(program, out)
        approved(it)
        # What the install line and an update fetch is the folder and not the image.
        packed = out / "Nova-mac.zip"
        packed.unlink(missing_ok=True)
        run("ditto", "-ck", "--keepParent", str(it), str(packed))
        say(packed)
        whole = image(it, out)
        approved(whole)
        return say(whole)
    to = out / "Nova.exe"
    shutil.copy(program, to)
    say(to)


if __name__ == "__main__":
    main()
