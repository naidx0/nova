"""Makes `list.txt` of the public suffix list: python3 make.py <public_suffix_list.dat>

The list is at https://publicsuffix.org/list/public_suffix_list.dat. Only the rules stay, sorted by their bytes, in the
letters that travel (`xn--`). An end of names in other letters (a rule of one part) stands there as it is typed too.
"""

import pathlib
import re
import sys

came = pathlib.Path(sys.argv[1]).read_text(encoding="utf-8")
version, commit = (re.search(rf"^// {it}: (\S+)$", came, re.M)[1] for it in ("VERSION", "COMMIT"))
rules = {it.split()[0] for it in came.splitlines() if it.strip() and not it.startswith("//")}


def travels(rule):
    parts = rule.lstrip("!").split(".")
    parts = [it if it.isascii() else "xn--" + it.encode("punycode").decode() for it in parts]
    return "!" * rule.startswith("!") + ".".join(parts)


lines = {travels(it) for it in rules} | {it for it in rules if "." not in it}
head = f"""// The public suffix list of {version}, commit {commit}.
// From https://publicsuffix.org/list/public_suffix_list.dat, made by make.py: the rules alone, sorted.
// Mozilla Public License 2.0, in LICENSE.txt beside it.
"""
to = pathlib.Path(__file__).with_name("list.txt")
to.write_bytes((head + "\n" + "\n".join(sorted(lines, key=str.encode)) + "\n").encode())
print(len(lines), "rules,", to.stat().st_size, "bytes")
