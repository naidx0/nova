"""Find lines that are duplicates after normalisation (see README.md)."""
import sys
import unicodedata


def normalize(text):
    text = unicodedata.normalize("NFKC", text).casefold()
    return " ".join(text.split())


def find_duplicates(lines):
    groups = []
    for i, line in enumerate(lines):
        key = normalize(line)
        if any(i in members for _, members in groups):
            continue
        members = [j for j, other in enumerate(lines) if normalize(other) == key]
        if len(members) > 1:
            groups.append((key, members))
    groups.sort(key=lambda g: g[1][0])
    return groups


def main(argv):
    if len(argv) != 2:
        print("usage: dupes.py FILE", file=sys.stderr)
        return 2
    with open(argv[1], encoding="utf-8") as f:
        lines = f.read().splitlines()
    for canonical, members in find_duplicates(lines):
        print(f"{canonical}\t{','.join(map(str, members))}")
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
