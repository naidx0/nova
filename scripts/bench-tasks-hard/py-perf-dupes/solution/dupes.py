"""Find lines that are duplicates after normalisation (see README.md)."""
import sys
import unicodedata


def normalize(text):
    text = unicodedata.normalize("NFKC", text).casefold()
    return " ".join(text.split())


def find_duplicates(lines):
    by_key = {}
    for i, line in enumerate(lines):
        by_key.setdefault(normalize(line), []).append(i)
    return [(key, members) for key, members in by_key.items() if len(members) > 1]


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
