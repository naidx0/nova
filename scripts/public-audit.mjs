#!/usr/bin/env node
// What must not go to a public mirror, read from the files git tracks:
//
//   node scripts/public-audit.mjs [--repo <dir>] [--json]
//
// Secrets (key and token shapes, private key blocks) fail the audit: exit 1. A key shape that is plainly a test fixture
// (an alphabet run, FAKE, EXAMPLE, repeated characters, a PEM header with no real base64 body after it) is counted as
// a fixture instead: the redaction tests need them. Everything else is listed for a person to
// decide before the mirror is pushed: home-folder paths, email addresses outside test domains, internal notes (handoffs,
// ledgers, council and verify reports, agent instructions), and files over 5 MB. It names no person: the patterns are
// generic, so this script can itself be public. Nothing is changed, pushed or published.
//
// A note is a document: code, test fixtures and bench tasks named like a handoff or a ledger are specimens. An agent
// instruction file (AGENTS.md, CLAUDE.md) is a note unless its first line is PUBLIC_MARK. scripts/public-tree.mjs
// imports isInternal and audit from here.
//
//   node scripts/public-audit.mjs --commits <base> [--repo <dir>]
//
// The pre-push step (hk.pkl): reads only the commits in <base>..HEAD, their messages and added lines, and fails naming
// the commit when one carries a key shape or a real name (pr-shape.mjs's namesPerson, the rules of seq-guards'
// no_person). Under a second: the whole tree's guards run on GitHub; a push only keeps what it adds from going public.
import { spawnSync } from "node:child_process";
import { readFileSync, realpathSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { namesPerson } from "./pr-shape.mjs";

// seq-guards' no_person skips its own file (which plants names for its controls) and its baseline: read from the guard.
const GUARD_SRC = readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "crates", "seq-guards", "tests", "no_person.rs"), "utf8");
const UNREAD = ["SELF", "BASELINE"].map((c) => new RegExp(`const ${c}: &str = "([^"]+)"`).exec(GUARD_SRC)[1]);

const SECRETS = [
  ["AWS access key", /\bAKIA[0-9A-Z]{16}\b/],
  ["Anthropic key", /\bsk-ant-[A-Za-z0-9_-]{20,}/],
  ["OpenAI-style key", /\bsk-(?:proj-)?[A-Za-z0-9]{32,}\b/],
  ["GitHub token", /\bgh[pousr]_[A-Za-z0-9]{36,}\b/],
  ["Slack token", /\bxox[abprs]-[A-Za-z0-9-]{10,}/],
  ["Google API key", /\bAIza[0-9A-Za-z_-]{35}\b/],
  ["private key block", /-----BEGIN (?:RSA |EC |OPENSSH |DSA |PGP )?PRIVATE KEY( BLOCK)?-----/],
];
// A home path starts a path (not `pages/home/mod.rs`), names an account (not `home/.local`) and is not a placeholder or a
// test fixture's made-up account (devuser and pcuser are what scripts/public-tree.mjs writes for the owner's).
const PLACEHOLDER = "runner|user|me|you|alice|bob|example|USERNAME|sam|[Aa]lex|owner|someone|al|jo|joe|ana|devuser|pcuser|linuxbrew";
const HOME = new RegExp(String.raw`(?:(?<![\w.$}-])\/Users\/|(?<![\w.$}-])\/home\/|\b[A-Za-z]:[\\/]+Users[\\/]+)(?!(?:${PLACEHOLDER})\b|<)[A-Za-z0-9][A-Za-z0-9._-]+`);
const EMAIL = /\b[A-Za-z0-9._%+-]+@[A-Za-z0-9.-]+\.[A-Za-z]{2,}\b/g;
const TEST_DOMAINS = /@(?:example\.(?:com|org|net)|[a-z0-9.-]*\.invalid|[a-z0-9.-]*\.test|localhost|users\.noreply\.github\.com|anthropic\.com|openai\.com)$/i;
export const INTERNAL = /(?:^|\/)(?:HANDOFF[^/]*|[^/]*ledger[^/]*|[^/]*council[^/]*|verify-reports?|\.claude|\.agents|AGENTS\.md|CLAUDE\.md)(?:\/|$)/i;
const SPECIMEN = /(?:^|\/)(?:fixtures|bench-tasks[^/]*)\//;
const CODE = /\.(?:rs|[cm]?[jt]sx?|py|sh|ps1)$/;
const AGENT_FILE = /(?:^|\/)(?:AGENTS|CLAUDE)\.md$/i;
/** The built-in agent profiles crates/core/src/profiles.rs compiles in: product source, not notes. */
const PROFILE = /^\.claude\/agents\/[^/]+\.md$/;
export const PUBLIC_MARK = "<!-- audience: public -->";
/** Whether `f` is an internal note. `firstLine` reads the file's first line (only asked for agent files). */
export function isInternal(f, firstLine = () => "") {
  if (PROFILE.test(f)) return false;
  if (/^\.(?:claude|agents)\//.test(f)) return true;
  if (!INTERNAL.test(f) || SPECIMEN.test(f) || CODE.test(f)) return false;
  if (AGENT_FILE.test(f)) return firstLine(f).trim() !== PUBLIC_MARK;
  return true;
}
const BIG = 5 * 1024 * 1024;
const FAKE_WORD = /abcdefgh|ABCDEFGH|FAKE|EXAMPLE|MARKER|TOKEN|0000|1234|xxxx|XXXX/;
/** A key-shaped match is a fixture when it reads as made up: a known fake word, or few distinct characters. */
const isFakeKey = (k) => FAKE_WORD.test(k) || new Set(k.slice(8)).size < 12;
/** A PEM header is real only when a base64 body line of 40 or more characters follows it. */
const isFakePem = (lines, i) => !/^[A-Za-z0-9+/=]{40,}$/.test((lines[i + 1] ?? "").trim());

/** Audits the files git tracks in `repo`; null when it is not a git repository. */
export function audit(repo) {
  const ls = spawnSync("git", ["-C", repo, "ls-files", "-z"], { encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
  if (ls.status !== 0) return null;
  const files = ls.stdout.split("\0").filter(Boolean);
  const firstLine = (f) => { try { return readFileSync(path.join(repo, f), "utf8").split("\n", 1)[0]; } catch { return ""; } };

  const found = { secrets: [], fixtures: 0, homePaths: [], emails: [], internal: [], large: [] };
  for (const f of files) {
    const full = path.join(repo, f);
    let size;
    try { size = statSync(full).size; } catch { continue; }
    if (isInternal(f, firstLine)) found.internal.push(f);
    if (size > BIG) { found.large.push({ file: f, mb: +(size / 1048576).toFixed(1) }); continue; }
    const buf = readFileSync(full);
    if (buf.includes(0)) continue; // binary
    const lines = buf.toString("utf8").split("\n");
    lines.forEach((line, i) => {
      const at = `${f}:${i + 1}`;
      for (const [kind, re] of SECRETS) {
        const m = line.match(re);
        if (!m) continue;
        const fake = kind === "private key block" ? isFakePem(lines, i) : isFakeKey(m[0]);
        if (fake) found.fixtures++; else found.secrets.push({ at, kind });
      }
      if (HOME.test(line)) found.homePaths.push(at);
      for (const m of line.match(EMAIL) ?? []) if (!TEST_DOMAINS.test(m)) found.emails.push({ at, email: m });
    });
}
return { files: files.length, ...found };
}

/** The key kind `line` carries, or null; `next` is the line after it (a PEM block's body). */
const secretIn = (line, next) => {
  for (const [kind, re] of SECRETS) {
    const m = line.match(re);
    if (m && !(kind === "private key block" ? !/^[A-Za-z0-9+/=]{40,}$/.test((next ?? "").trim()) : isFakeKey(m[0]))) return kind;
  }
  return null;
};

/** What the commits in base..HEAD would make public that must not be: one sentence per message or added line. */
export function exposed(repo, base) {
  const r = spawnSync("git", ["-C", repo, "log", "-p", "-U0", "--no-color", "--no-ext-diff", "--format=%x1e%H%n%B%x1f", `${base}..HEAD`], { encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
  if (r.status !== 0) throw new Error(`git log ${base}..HEAD: ${r.stderr.trim()}`);
  const out = [];
  for (const commit of r.stdout.split("\x1e").filter(Boolean)) {
    const [head, diff = ""] = commit.split("\x1f");
    const sha = head.slice(0, 8);
    const check = (lines, where) => lines.forEach((l, i) => {
      const kind = secretIn(l, lines[i + 1]);
      if (kind) out.push(`${kind} in ${where}`);
      if (namesPerson(l)) out.push(`a real name in ${where}: "${l.trim().slice(0, 80)}"`);
    });
    check(head.slice(41).split("\n"), `the message of commit ${sha}`);
    for (const file of diff.split(/^diff --git /m).slice(1)) {
      const name = /^\+\+\+ b\/(.*)$/m.exec(file)?.[1];
      if (name && !UNREAD.includes(name)) check(file.split("\n").filter((l) => l.startsWith("+") && !l.startsWith("+++ ")).map((l) => l.slice(1)), `${name}, commit ${sha}`);
    }
  }
  return out;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const repo = path.resolve(args.includes("--repo") ? args[args.indexOf("--repo") + 1] : process.cwd());
  const asJson = args.includes("--json");
  if (args.includes("--commits")) {
    const found = exposed(repo, args[args.indexOf("--commits") + 1]);
    for (const f of found) console.error(`public: ${f}`);
    console.log(found.length ? "public: these would go public with the push; rewrite the commits before pushing" : "public: no key or real name in the pushed commits");
    process.exit(found.length ? 1 : 0);
  }
  const result = audit(repo);
  if (!result) { console.error(`not a git repository: ${repo}`); process.exit(2); }
  const { files: count, ...found } = result;
  if (asJson) {
    console.log(JSON.stringify(result, null, 2));
  } else {
    const head = (xs, n = 20) => xs.slice(0, n).map((x) => `  ${typeof x === "string" ? x : Object.values(x).join("  ")}`).join("\n") + (xs.length > n ? `\n  ... ${xs.length - n} more` : "");
    console.log(`public audit of ${repo}: ${count} tracked files`);
    console.log(`secrets: ${found.secrets.length}${found.secrets.length ? "\n" + head(found.secrets) : ""} (test fixtures with a key shape: ${found.fixtures})`);
    console.log(`home-folder paths: ${found.homePaths.length}${found.homePaths.length ? "\n" + head(found.homePaths) : ""}`);
    console.log(`emails outside test domains: ${found.emails.length}${found.emails.length ? "\n" + head(found.emails) : ""}`);
    console.log(`internal notes: ${found.internal.length}${found.internal.length ? "\n" + head(found.internal) : ""}`);
    console.log(`files over 5 MB: ${found.large.length}${found.large.length ? "\n" + head(found.large) : ""}`);
}
process.exit(found.secrets.length ? 1 : 0);
}
