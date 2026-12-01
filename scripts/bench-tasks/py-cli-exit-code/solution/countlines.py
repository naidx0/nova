"""countlines.py <file>: print the number of lines in the file. A missing file is an error."""
import sys


def main(argv):
    if len(argv) != 2:
        print("usage: countlines.py <file>", file=sys.stderr)
        return 2
    try:
        with open(argv[1], encoding="utf-8") as f:
            print(sum(1 for _ in f))
    except OSError as e:
        print(f"countlines: {e}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
