"""Which tests there are and which of them a filter of `cargo nextest -E` names, read from the code in a second and without a build.
   python3 tools/cloud/there.py linux:engine:"package(nova-desk) & test(/swap/)"     says them, one in a line

It follows `mod`, `#[path]` and `#[cfg]` from each target. What a macro makes is found where its name stands in the call."""
import collections, fnmatch, os, re, sys

Test = collections.namedtuple("Test", "package kind binary name ignored file line maybe")
SYSTEM = {
    "linux": {"unix", "test", "debug_assertions", 'target_os="linux"', 'target_family="unix"', 'target_arch="x86_64"', 'target_env="gnu"'},
    "mac": {"unix", "test", "debug_assertions", 'target_os="macos"', 'target_family="unix"', 'target_arch="aarch64"', 'target_vendor="apple"'},
    "windows": {"windows", "test", "debug_assertions", 'target_os="windows"', 'target_family="windows"', 'target_arch="x86_64"', 'target_env="msvc"'},
}
# What the build script of the kit says on all three (`stencil_cfg::emit`).
for it in SYSTEM.values(): it.update(("native", "hosts", "desktop"))
ITEM = re.compile(r"""^([ \t]*)(?:(\#!?\[(?:[^\[\]"]|"(?:[^"\\]|\\.)*"|\[[^\[\]]*\])*\])[ ]*(?://.*)?$
    |(?:pub(?:\([^)\n]*\))?[ ])?mod[ ](\w+)[ ]?([;{])(.*)
    |(?:pub(?:\([^)\n]*\))?[ ])?(?:async[ ]|unsafe[ ]|const[ ])*fn[ ]([\w$]+)
    |(\})
    |(macro_rules!)[ ](\w+)
    |([a-z_]+)![ ]?[{(]
    |[^\s/].*)""", re.M | re.X)


def holds(cfg, on):
    """Whether `cfg(...)` holds on that system: True, False, or None where a feature decides."""
    words = re.findall(r'[\w]+\s*=\s*"[^"]*"|\w+|[(),]', cfg)
    def one(at):
        word = re.sub(r"\s*=\s*", "=", words[at])
        if at + 1 < len(words) and words[at + 1] == "(":
            parts, at = [], at + 2
            while words[at] != ")":
                it, at = one(at)
                parts.append(it)
                if words[at] == ",": at += 1
            if word == "not": return None if parts[0] is None else not parts[0], at + 1
            if word == "any": return True if True in parts else None if None in parts else False, at + 1
            return False if False in parts else None if None in parts else True, at + 1
        if word in ("true", "false"): return word == "true", at + 1
        return None if word.startswith("feature") else word in SYSTEM[on], at + 1
    return one(0)[0]


def parts(folder):
    """What this needs of a Cargo.toml. The Python of a Mac cannot read one."""
    out = {"package": {}, "bin": [], "test": []}
    with open(os.path.join(folder, "Cargo.toml"), encoding="utf8") as file: text = file.read()
    for many, head, body in re.findall(r"^(\[?)\[([\w.-]+)\]\]?[^\n]*\n(.*?)(?=^\[|\Z)", text, re.M | re.S):
        it = {k: v[1:-1] if v[0] == '"' else v == "true" for k, v in re.findall(r"""^([\w-]+)\s*=\s*("[^"]*"|true|false)""", body, re.M)}
        if many: out.setdefault(head, []).append(it)
        elif not isinstance(out.get(head), list): out[head] = it
    return out


def targets(folder, name, on):
    """The targets of a crate that hold tests: (kind, name, root file)."""
    said = parts(folder)
    at = lambda *it: os.path.join(folder, *it)
    out, own = [], set()
    if os.path.exists(at("src/lib.rs")) and said.get("lib", {}).get("test", True): out.append(("lib", name, at("src/lib.rs")))
    for one in said.get("bin", []):
        path = at(one.get("path", f"src/bin/{one['name']}.rs" if one["name"] != name else "src/main.rs"))
        own.add(os.path.normpath(path))
        if one.get("test", True): out.append(("bin", one["name"], path))
    if os.path.exists(at("src/main.rs")) and os.path.normpath(at("src/main.rs")) not in own: out.append(("bin", name, at("src/main.rs")))
    def found(where, kind):
        if not os.path.isdir(at(where)): return
        for it in sorted(os.listdir(at(where))):
            path = at(where, it) if it.endswith(".rs") else at(where, it, "main.rs")
            if os.path.exists(path) and os.path.normpath(path) not in own: out.append((kind, it.removesuffix(".rs"), path))
    if said["package"].get("autobins", True): found("src/bin", "bin")
    for one in said.get("test", []):
        path = at(one.get("path", f"tests/{one['name']}.rs"))
        own.add(os.path.normpath(path))
        if one.get("test", True): out.append(("test" if one.get("harness", True) else "own", one["name"], path))
    if said["package"].get("autotests", True): found("tests", "test")
    return out


def folders_of(root, part):
    if part == "engine": folders = [os.path.join(root, "crates", it) for it in sorted(os.listdir(os.path.join(root, "crates")))]
    else: folders = [os.path.join(root, "window" if part == "window" else "window/vendor/stencil-gfx")]
    return [it for it in folders if os.path.exists(os.path.join(it, "Cargo.toml"))]


def programs(root, part):
    """The names of all crates and of all that holds tests. A filter with another one in it cannot be read."""
    out = {"package": set(), "binary": set()}
    for folder in folders_of(root, part):
        name = parts(folder)["package"]["name"]
        out["package"].add(name)
        out["binary"].update(it[1] for it in targets(folder, name, "linux"))
    return out


def tests(root, part, on):
    """All tests of `engine`, `window` or `kit` on that system."""
    out = []
    for folder in folders_of(root, part):
        name = parts(folder)["package"]["name"]
        if part == "engine" and on == "linux" and name in ("nova-windows", "nova-pages", "nova-chrome"): continue
        for kind, binary, path in targets(folder, name, on):
            read(root, path, [], True, False, on, (name, kind, binary), out, set())
    return out


def read(root, path, module, is_root, maybe, on, whose, out, seen):
    if (path, tuple(module)) in seen or not os.path.exists(path): return
    seen.add((path, tuple(module)))
    with open(path, encoding="utf8", errors="replace") as file: text = file.read()
    if whose[1] != "own" and "#[" not in text and "mod " not in text: return
    here = os.path.dirname(path)
    if not is_root and os.path.basename(path) != "mod.rs": here = os.path.join(here, os.path.basename(path)[:-3])
    # Each open module: how far in it stands, its name, whether it is there at all.
    stack, before, macros, making, line, counted = [], [], set(), None, 1, 0
    for it in ITEM.finditer(text):
        space, attribute, mod, opens, rest, fn, shut, _, macro, call = it.groups()
        depth = len(space)
        if attribute:
            if attribute.startswith("#!"):
                cfg = re.match(r"#!\[cfg\((.*)\)\]$", attribute, re.S)
                if cfg and not stack:
                    there = holds(cfg[1], on)
                    if there is False: return
                    maybe = maybe or there is None
            else: before.append(attribute)
            continue
        said, before = before, []
        if shut:
            if stack and stack[-1][0] == depth: stack.pop()
            if making == depth: making = None
            continue
        if macro:
            making = depth
            body = text[it.end():text.find("\n" + space + "}", it.end())]
            if re.search(r"#\[(tokio::)?test\b", body): macros.add(macro)
            continue
        there = True
        for one in said:
            cfg = re.match(r"#\[cfg\((.*)\)\]$", one, re.S)
            if cfg:
                it_holds = holds(cfg[1], on)
                there = False if there is False or it_holds is False else None if there is None or it_holds is None else True
        dead = any(one[2] is False for one in stack) or there is False
        unsure = maybe or there is None or any(one[2] is None for one in stack)
        inside = [one[1] for one in stack]
        line, counted = line + text.count("\n", counted, it.start()), it.start()
        if mod:
            if opens == "{":
                if "}" not in rest: stack.append((depth, mod, there))
                continue
            if dead: continue
            paths = [one for one in said if "path" in one]
            other = None
            for one in paths:
                plain = re.match(r'#\[path\s*=\s*"([^"]*)"\]', one)
                chosen = re.match(r'#\[cfg_attr\((.*),\s*path\s*=\s*"([^"]*)"\s*,?\s*\)\]$', one, re.S)
                if plain: other = plain[1]
                elif chosen and holds(chosen[1], on) is not False: other = chosen[2]
            if other:
                # Beside the file itself, and in the folder of the module only where the line stands within one.
                base = os.path.join(here, *inside) if inside else os.path.dirname(path)
                file = os.path.normpath(os.path.join(base, other))
                read(root, file, module + inside + [mod], True, unsure, on, whose, out, seen)
            else:
                base = os.path.join(here, *inside)
                for file, main in ((os.path.join(base, mod + ".rs"), False), (os.path.join(base, mod, "mod.rs"), False)):
                    read(root, file, module + inside + [mod], main, unsure, on, whose, out, seen)
        elif fn:
            marks = [one for one in said if re.match(r"#\[(tokio::)?test\b", one)]
            marks += [one for one in said if (on_it := re.match(r"#\[cfg_attr\((.*),\s*(?:tokio::)?test\b", one, re.S)) and holds(on_it[1], on) is not False]
            # One without the usual frame names its tests somewhere in its own code: any function may be one.
            if not marks and whose[1] != "own": continue
            if making is not None: continue
            ignored = any(re.match(r"#\[ignore\b", one) or (off := re.match(r"#\[cfg_attr\((.*),\s*ignore\b", one, re.S)) and holds(off[1], on) is not False for one in said)
            if not dead: out.append(Test(*whose, fn if whose[1] == "own" else "::".join(module + inside + [fn]), ignored, os.path.relpath(path, root).replace(os.sep, "/"), line, unsure or whose[1] == "own"))
        elif call and not dead and call in macros:
            end = text.find("\n", it.start())
            if text[end - 1] not in "};)": end = text.find("\n" + space + "}", it.start())
            for name in re.findall(r"\b[a-z]\w*_\w+\b", text[it.end():end if end > 0 else it.end()]):
                out.append(Test(*whose, "::".join(module + inside + [name]), False, os.path.relpath(path, root).replace(os.sep, "/"), line, True))


class Wrong(Exception):
    pass


def chosen(only, all_tests, known=None):
    """What the filter names, or Wrong with what cannot be read in it. `known`: what `programs` said."""
    at, whole = 0, only.strip() or "all()"
    def blank():
        nonlocal at
        while at < len(whole) and whole[at].isspace(): at += 1
    def takes(*words):
        nonlocal at
        blank()
        for word in words:
            if whole.startswith(word, at) and not (word.isalpha() and re.match(r"[\w(]", whole[at + len(word):at + len(word) + 1]) and word != "not"):
                at += len(word)
                return word
    def one():
        nonlocal at
        if takes("not ", "!"): return (lambda inner: lambda it: not inner(it))(one())
        if takes("("):
            inner = some()
            if not takes(")"): raise Wrong(f"a bracket is not shut at: {whole[at:at + 40]}")
            return inner
        name = re.compile(r"[a-z_]+\(").match(whole, at)
        if not name: raise Wrong(f"not a filter: {whole[at:at + 40] or 'its end is missing'}")
        at, what = name.end(), name[0][:-1]
        blank()
        if whole.startswith("/", at):
            end = at + 1
            while end < len(whole) and whole[end] != "/": end += 2 if whole[end] == "\\" else 1
            try: rule = re.compile(whole[at + 1:end])
            except re.error as why: raise Wrong(f"not a pattern: {whole[at:end + 1]}: {why}")
            at, fits, said = end + 1, rule.search, whole[at:end + 1]
        else:
            end = whole.find(")", at)
            if end < 0: raise Wrong(f"a bracket is not shut at: {whole[at:at + 40]}")
            said, at = whole[at:end].strip(), end
            if said[:1] == "=": fits = said[1:].__eq__
            elif said[:1] == "~": fits = lambda name, word=said[1:]: word in name
            elif said[:1] == "#" or what in ("package", "binary", "binary_id", "deps", "rdeps"):
                fits = lambda name, word=said.lstrip("#"): fnmatch.fnmatchcase(name, word)
            else: fits = lambda name, word=said: word in name
        if not takes(")"): raise Wrong(f"a bracket is not shut at: {whole[at:at + 40]}")
        if known and what in known and not any(fits(it) for it in known[what]): raise Wrong(f"there is no {what} {said}")
        if what in ("all", "default"): return lambda it: True
        if what == "none": return lambda it: False
        if what == "test":
            if not said.strip("/=~#"): raise Wrong("test() without a name")
            return lambda it: bool(fits(it.name))
        if what == "package": return lambda it: bool(fits(it.package))
        if what == "binary": return lambda it: bool(fits(it.binary))
        if what == "kind": return lambda it: bool(fits(it.kind))
        if what == "binary_id": return lambda it: bool(fits(it.package if it.kind == "lib" else f"{it.package}::{'bin/' if it.kind == 'bin' else ''}{it.binary}"))
        # By what depends on what: not worked out here.
        if what in ("deps", "rdeps", "platform", "group"): return lambda it: True
        raise Wrong(f"not a filter: {what}()")
    def both():
        left = one()
        while True:
            word = takes("&", "and", "-")
            if not word: return left
            left = (lambda a, b, less: lambda it: a(it) and b(it) != less)(left, one(), word == "-")
    def some():
        left = both()
        while takes("|", "or", "+"): left = (lambda a, b: lambda it: a(it) or b(it))(left, both())
        return left
    rule = some()
    blank()
    if at < len(whole): raise Wrong(f"not a filter: {whole[at:at + 40]}")
    return [it for it in all_tests if rule(it)]


if __name__ == "__main__":
    if len(sys.argv) != 2: sys.exit(__doc__)
    on, part, only = (sys.argv[1].split(":", 2) + ["", ""])[:3]
    try: found = chosen(only, tests(os.getcwd(), part, on), programs(os.getcwd(), part))
    except Wrong as why: sys.exit(str(why))
    for it in found: print(f"{it.package} {it.kind} {it.binary} {it.name}{'  only when asked for' if it.ignored else ''}  {it.file}:{it.line}")
    print(f"{len(found)} tests", file=sys.stderr)
