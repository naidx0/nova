"""What a target folder weighs: ours and of others, by kind of file."""
import collections, os, pathlib, re, sys

top = pathlib.Path(sys.argv[1])
OURS = re.compile(r"^(lib)?(nova|chrome_relay|little|fake|pretend|desk_window)[-_a-z]*")
sums, counts, big = collections.Counter(), collections.Counter(), []
for folder, _, files in os.walk(top):
    for name in files:
        path = pathlib.Path(folder) / name
        try: size = path.stat().st_size
        except OSError: continue
        part = path.relative_to(top).parts
        kind = "/".join(part[1:2]) if len(part) > 2 else "(top)"
        if kind == "deps":
            whose = "ours" if OURS.match(name.lower()) else "others"
            # A test program has the name of its file in tests/.
            if whose == "others" and path.suffix in ("", ".exe", ".pdb") : whose = "programs"
        elif kind in ("build", ".fingerprint"): whose = "ours" if part[2].startswith("nova") else "others"
        else: whose = "-"
        k = (kind, whose, path.suffix if re.fullmatch(r"\.[a-z]{1,6}", path.suffix) else "(none)")
        sums[k] += size; counts[k] += 1; big.append((size, str(path)))
print("SIZE all", round(sum(sums.values()) / 1e6), "MB in", sum(counts.values()), "files")
for k, v in sums.most_common(28): print(f"SIZE {v / 1e6:9.1f} MB {counts[k]:6} files  {' '.join(k)}")
for size, path in sorted(big, reverse=True)[:25]: print(f"BIG {size / 1e6:8.1f} MB {path}")
