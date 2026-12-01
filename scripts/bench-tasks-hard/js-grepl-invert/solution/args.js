// Command-line parsing for grepl (see README.md).
const LONG = { "ignore-case": "ignoreCase", count: "count", "line-number": "lineNumber", invert: "invert", help: "help" };
const SHORT = { i: "ignoreCase", c: "count", n: "lineNumber", v: "invert", h: "help" };

class UsageError extends Error {}

function usage() {
  return [
    "usage: grepl [options] PATTERN FILE...",
    "",
    "  -i, --ignore-case   match case-insensitively",
    "  -c, --count         print only the number of selected lines per file",
    "  -n, --line-number   prefix each line with its line number",
    "  -v, --invert        select the lines that do not match",
    "  -h, --help          show this help",
    "",
    "exit status: 0 if a line was selected, 1 if none, 2 on a usage error",
  ].join("\n");
}

function parseArgs(argv) {
  const opts = { ignoreCase: false, count: false, lineNumber: false, invert: false, help: false };
  const positional = [];
  let i = 0;
  for (; i < argv.length; i++) {
    const a = argv[i];
    if (a === "--") { positional.push(...argv.slice(i + 1)); break; }
    if (a.startsWith("--")) {
      const key = LONG[a.slice(2)];
      if (!key) throw new UsageError(`unknown option ${a}`);
      opts[key] = true;
    } else if (a.startsWith("-") && a.length > 1) {
      for (const ch of a.slice(1)) {
        const key = SHORT[ch];
        if (!key) throw new UsageError(`unknown option -${ch}`);
        opts[key] = true;
      }
    } else {
      positional.push(a);
    }
  }
  if (opts.help) return { opts, pattern: null, files: [] };
  if (positional.length < 2) throw new UsageError("need a PATTERN and at least one FILE");
  return { opts, pattern: positional[0], files: positional.slice(1) };
}

module.exports = { parseArgs, usage, UsageError };
