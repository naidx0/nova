"""Makes the one file that people get.

  python tools/pack.py [--out <folder>]        builds, and writes Nova.exe there (on a Mac: Nova.app and Nova.dmg, on Linux
                                               the Nova without a window for a computer like this one: it needs musl-gcc)
  python tools/pack.py --list <file>...        writes latest.txt beside all packed files: what is offered to every
                                               Nova that looks, signed with the key in NOVA_SIGN (64 letters of hex).
                                               It fetches the version before this one, makes the small files that people
                                               get in place of a whole one, and says at the end what to put into the
                                               release. Some minutes and 1 GB of memory; --raw makes only the list
  python tools/pack.py --as "0.2.0" <file>     for tries: a copy of <file> that says it is 0.2.0 when it runs with
                                               NOVA_SETUP_TRY. "0.2.0 ends" and "0.2.0 no-window" fail on purpose

A program built any other way never settles down on a computer: only this one says NOVA_PACKED while it builds. It says
its version, commit, size and sum, and refuses one that names the folders of whoever built it. It
takes half an hour.
"""

import argparse, gzip, hashlib, json, os, pathlib, plistlib, re, shutil, subprocess, sys, tempfile, time

HERE = pathlib.Path(__file__).resolve().parents[1]
MAC = sys.platform == "darwin"
# What a Mac knows Nova by. It stays: page sign-ins and what the person allowed hang on it.
ID = "app.trysequence.nova"
# The packed files, and for whom each is.
SYSTEMS = {"Nova-mac.zip": "macos-aarch64", "Nova.exe": "windows-x86_64",
           "nova-linux-x86_64": "linux-x86_64", "nova-linux-aarch64": "linux-aarch64"}
# What each of them is called in its place on a computer: `PROGRAM` in crates/nova-setup.
PLACES = {"macos-aarch64": "Nova.app", "windows-x86_64": "Nova.exe", "linux-x86_64": "nova", "linux-aarch64": "nova"}
RELEASES = "naidx0/nova/releases"
# The first version that can read small files. One before it fetches the raw file, so nothing is made for it.
READS = (0, 0, 11)
# No Nova reads a list that is longer: `LIST` in crates/nova-setup/src/update.rs.
LONGEST = 64 << 10


def run(*words, **more):
    return subprocess.run(words, cwd=HERE, check=True, **more)


def ask(*words):
    return run(*words, stdout=subprocess.PIPE, text=True).stdout.strip()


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


def offer(files, raw):
    """The list that `crates/nova-setup/src/update.rs` believes, for the packed files of all systems at once. The key stays in
    the environment."""
    to, began = files[0].parent / "latest.txt", time.time()
    raws = [{"system": SYSTEMS[it.name], "name": it.name, "size": it.stat().st_size, "sha256": summed(it)} for it in files]
    says = {"version": version(), "made": int(time.time()), "files": raws}
    # First without the small files: whatever happens to those, this one can go out.
    to.write_bytes(signed(json.dumps(says).encode()))
    print(to, version(), "for", ", ".join(it["system"] for it in raws), flush=True)
    more, entries = [], []
    if not raw:
        more = for_install(files)
        entries, made = small(files)
        more += made
    if entries:
        list_ = signed(json.dumps({**says, "small": entries}).encode())
        if len(list_) > LONGEST:
            sys.exit(f"The list has {len(list_)} bytes and no Nova reads one of more than {LONGEST}. The one without small files stays.")
        to.write_bytes(list_)
    all_ = ", ".join(f"{it.name} ({size(it.stat().st_size)})" for it in [to, *files, *more])
    print(f"Done in {time.time() - began:.0f} s. Put these into the release v{version()}, beside Nova.dmg, the install scripts "
          f"and SHA256SUMS: {all_}.")


def size(bytes_):
    return f"{bytes_ / 1e6:.1f} MB" if bytes_ >= 1e5 else f"{bytes_ / 1e3:.1f} KB"


def summed(file):
    sum_ = hashlib.sha256()
    with open(file, "rb") as it:
        while some := it.read(1 << 20):
            sum_.update(some)
    return sum_.hexdigest()


def for_install(files):
    """What `install/install.ps1` fetches: Windows opens this kind of packed file by itself."""
    made = []
    for file in files:
        if file.name != "Nova.exe":
            continue
        to = file.with_name("Nova.exe.gz")
        # The one that was made with the program stays: its sum may stand somewhere already.
        if not to.exists() or hashlib.sha256(gzip.decompress(to.read_bytes())).hexdigest() != summed(file):
            to.write_bytes(gzip.compress(file.read_bytes(), 9, mtime=0))
        made.append(to)
    return made


def small(files):
    """Beside each raw file: all of it packed, and what changed since the version before. Gives their entries and the files.
    Whatever goes wrong here is said and left out: every Nova goes on with the next larger file by itself."""
    entries, made, before = [], [], None
    tool = ("cargo", "run", "-q", "--release", "--locked", "-p", "nova-setup", "--example", "small", "--")
    try:
        before = the_one_before()
        if not before:
            print("No small files: no version before this one can read them.")
            return entries, made
        print(f"Now the small files that people get in place of the whole ones, a minute or two for each. Most people have {before}.", flush=True)
    except WRONG as why:
        print(f"Now the small files that people get in place of the whole ones. The version before could not be found, so all is only packed. {said(why)}", flush=True)
    try:
        run("cargo", "build", "-q", "--release", "--locked", "-p", "nova-setup", "--example", "small")
    except WRONG as why:
        print(f"None: what makes them could not be built. {said(why)}")
        return entries, made
    with tempfile.TemporaryDirectory(dir=files[0].parent, prefix="small-") as room:
        for file in files:
            system, most = SYSTEMS[file.name], file.stat().st_size
            if PLACES[system] == "Nova.app" and os.name == "nt":
                print(f"  {system}: none. Windows does not keep that a Mac's program may run, so make them on a Mac or on Linux", flush=True)
                continue
            for from_ in [None, before] if before else [None]:
                to = file.with_name(f"Nova-{version()}-{system}" + (f"-from-{from_}" if from_ else "") + ".small")
                what, at = f"{system}, " + (f"what changed since {from_}" if from_ else "all of it, packed"), time.time()
                try:
                    words = [str(placed(file, system, pathlib.Path(room) / "new")), str(to)]
                    if from_:
                        words += [from_, str(placed(fetched(from_, file), system, pathlib.Path(room) / "old"))]
                    entry = json.loads(ask(*tool, *words))
                except WRONG as why:
                    print(f"  {what}: left out. {said(why)}", flush=True)
                    to.unlink(missing_ok=True)
                    continue
                if entry["size"] >= most:
                    print(f"  {what}: left out, it is no smaller", flush=True)
                    to.unlink()
                    continue
                # What changed is worth a file only where it is less than all of it packed.
                most = entry["size"]
                entries.append({"system": system, "name": to.name, **{key: it for key, it in entry.items() if it is not None}})
                made.append(to)
                print(f"  {what}: {size(most)} in place of {size(file.stat().st_size)}, in {time.time() - at:.0f} s", flush=True)
    if made:
        print("Each of them was opened once and made the very same program.")
    return entries, made


# What can go wrong with a file, a line or another program.
WRONG = (OSError, ValueError, KeyError, IndexError, subprocess.CalledProcessError)


def said(why):
    return (getattr(why, "stderr", None) or str(why)).strip()


def curl(*words):
    return subprocess.run(["curl", "-fsSL", "--retry", "3", *words], check=True, capture_output=True, text=True).stdout


def fetches(from_, name, to):
    """Whole or not at all."""
    part = to.with_name(to.name + ".part")
    curl(f"https://github.com/{RELEASES}/download/v{from_}/{name}", "-o", str(part))
    part.replace(to)


def the_one_before():
    """The version that most people have. Nothing when it cannot read small files."""
    number = lambda it: tuple(int(n) for n in it.split("."))
    all_ = [it["tag_name"][1:] for it in json.loads(curl(f"https://api.github.com/repos/{RELEASES}?per_page=30"))
            if re.fullmatch(r"v\d+\.\d+\.\d+", it["tag_name"]) and not it["draft"] and not it["prerelease"]]
    before = max((it for it in all_ if number(it) < number(version())), key=number, default=None)
    return before if before and number(before) >= READS else None


def fetched(from_, file):
    """The same file of an earlier version. It is kept beside the new ones."""
    room = file.parent / "before" / from_
    there = room / file.name
    room.mkdir(parents=True, exist_ok=True)
    if not (room / "latest.txt").exists():
        fetches(from_, "latest.txt", room / "latest.txt")
    list_ = json.loads((room / "latest.txt").read_text(encoding="utf-8").split("\n", 1)[1])
    want = next((it["sha256"] for it in list_["files"] if it["system"] == SYSTEMS[file.name]), None)
    if not want:
        raise ValueError(f"{from_} was not made for it")
    if not there.exists():
        fetches(from_, file.name, there)
    if summed(there) != want:
        there.unlink()
        raise ValueError(f"{file.name} of {from_} is not the one that was published")
    return there


def placed(file, system, room):
    """A new folder with nothing in it but the program, as it lies on a computer."""
    shutil.rmtree(room, ignore_errors=True)
    room.mkdir()
    if PLACES[system] == "Nova.app":
        words = ["ditto", "-xk", str(file), str(room)] if MAC else ["unzip", "-q", str(file), "-d", str(room)]
        subprocess.run(words, check=True, capture_output=True, text=True)
        # Without that right a Mac takes the app, cannot start it, goes back and never wants this version again.
        if not os.access(room / "Nova.app/Contents/MacOS/Nova", os.X_OK):
            raise ValueError("its program has no right to run")
    else:
        shutil.copy(file, room / PLACES[system])
    return room


def signed(words):
    return run("cargo", "run", "-q", "-p", "nova-setup", "--bin", "sign", input=words, capture_output=True).stdout


def main():
    words = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    words.add_argument("--out", type=pathlib.Path)
    words.add_argument("--list", dest="offer", type=pathlib.Path, nargs="+")
    words.add_argument("--raw", action="store_true")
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
        return offer([file.resolve() for file in it.offer], it.raw)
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
    for_install([to])
    say(to)


if __name__ == "__main__":
    main()
