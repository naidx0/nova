#!/usr/bin/env node
// grepl: a small grep (see README.md).
const fs = require("node:fs");
const { parseArgs, usage, UsageError } = require("./args.js");

/** Select the lines of `text` for `opts`; returns [{ n, line }] with 1-based line numbers. */
function select(text, pattern, opts) {
  const re = new RegExp(pattern, opts.ignoreCase ? "i" : "");
  const lines = text.split(/\r?\n/);
  if (lines.length && lines[lines.length - 1] === "") lines.pop();
  const out = [];
  lines.forEach((line, i) => {
    if (re.test(line) !== Boolean(opts.invert)) out.push({ n: i + 1, line });
  });
  return out;
}

function main(argv, stdout, stderr) {
  let parsed;
  try {
    parsed = parseArgs(argv);
  } catch (e) {
    if (!(e instanceof UsageError)) throw e;
    stderr(`grepl: ${e.message}\n${usage()}\n`);
    return 2;
  }
  const { opts, pattern, files } = parsed;
  if (opts.help) { stdout(usage() + "\n"); return 0; }
  let selected = 0;
  const prefix = files.length > 1;
  for (const file of files) {
    let text;
    try {
      text = fs.readFileSync(file, "utf8");
    } catch (e) {
      stderr(`grepl: ${file}: ${e.code === "ENOENT" ? "no such file" : e.message}\n`);
      return 2;
    }
    const hits = select(text, pattern, opts);
    selected += hits.length;
    if (opts.count) {
      stdout(`${prefix ? file + ":" : ""}${hits.length}\n`);
      continue;
    }
    for (const { n, line } of hits) stdout(`${prefix ? file + ":" : ""}${opts.lineNumber ? n + ":" : ""}${line}\n`);
  }
  return selected ? 0 : 1;
}

if (require.main === module) {
  process.exitCode = main(process.argv.slice(2), (s) => process.stdout.write(s), (s) => process.stderr.write(s));
}

module.exports = { main, select };
