"""run_report.py FILE: print the per-category expense report for a CSV file."""
import sys

from report.reader import read_rows
from report.render import table
from report.summarize import totals


def main(argv):
    if len(argv) != 2:
        print("usage: run_report.py FILE", file=sys.stderr)
        return 2
    sys.stdout.write(table(totals(read_rows(argv[1]))))
    return 0


if __name__ == "__main__":
    sys.exit(main(sys.argv))
