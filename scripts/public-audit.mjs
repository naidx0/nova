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
//   node scripts/public-audit.mjs --push | --commits <base> [--repo <dir>]
//
// The pre-push step (hk.pkl, --push): reads only the commits the push adds (scripts/push-refs.mjs), their messages and
// added lines (a merge's resolution too), and fails naming the commit and file when one carries a key shape or a real
// name (pr-shape.mjs's namesPerson: no_person's person and private-name rules, not its walk, shot or review ones). It
// skips what no_person skips, read from the guard. It prints where, never a key, and never a line that holds one. A key
// already in a remote's main is not new. A key split across lines or built by joining strings is not seen. Under a
// second; the whole tree's guards and gitleaks run on GitHub. --commits <base> reads <base>..HEAD instead.
import { spawnSync } from "node:child_process";
import { readFileSync, realpathSync, statSync } from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { namesPerson } from "./pr-shape.mjs";
import { pushPlan } from "./push-refs.mjs";

// What seq-guards' no_person never reads, read from the guard: its own file (it plants names for its controls), its
// baseline, its skipped folders (vendored code among them) and its binary extensions.
const GUARD_SRC = readFileSync(path.join(path.dirname(fileURLToPath(import.meta.url)), "..", "crates", "seq-guards", "tests", "no_person.rs"), "utf8");
/** A `const NAME: [&str; N] = [...]` (or `: &str = "..."`) of a Rust source, as its strings. Comments are dropped first,
 *  and an array whose string count is not its declared length throws: a shape this does not expect is not guessed at. */
export function guardStrings(src, name) {
  const m = new RegExp(`const ${name}: (\\[&str; (\\d+)\\]|&str) = ([^;]+);`).exec(src);
  if (!m) throw new Error(`no_person.rs has no const ${name} of the shape this reads`);
  const strings = [...m[3].replace(/\/\/[^\n]*/g, "").matchAll(/"([^"\\]+)"/g)].map((x) => x[1]);
  if (strings.length !== (m[2] ? Number(m[2]) : 1)) throw new Error(`no_person.rs's ${name} holds ${strings.length} strings, not ${m[2] ?? 1}`);
  return strings;
}
const [SELF, BASELINE] = ["SELF", "BASELINE"].map((c) => guardStrings(GUARD_SRC, c)[0]);
const SKIP_DIRS = guardStrings(GUARD_SRC, "SKIP_DIRS"), BINARY = guardStrings(GUARD_SRC, "BINARY");
/** Whether no_person leaves `file` (repo-relative) unread. Only the name rules follow it: keys are read everywhere. */
export const unread = (file) => file === SELF || file === BASELINE || file.split("/").slice(0, -1).some((d) => SKIP_DIRS.includes(d)) || BINARY.includes(path.extname(file).slice(1).toLowerCase());

const SECRETS = [
  ["AWS access key", /\bAKIA[0-9A-Z]{16}\b/],
  ["Anthropic key", /\bsk-ant-[A-Za-z0-9_-]{20,}/],
  ["OpenAI-style key", /\bsk-(?:proj-)?[A-Za-z0-9]{32,}\b/],
  ["OpenAI project or service key", /\bsk-(?:proj|svcacct|admin)-[A-Za-z0-9_-]{40,}/],
  ["OpenRouter key", /\bsk-or-v1-[0-9a-f]{64}\b/],
  ["GitHub token", /\bgh[pousr]_[A-Za-z0-9]{36,}\b/],
  ["GitHub fine-grained token", /\bgithub_pat_[A-Za-z0-9_]{50,}/],
  ["GitLab token", /\bglpat-[A-Za-z0-9_-]{20,}/],
  ["Hugging Face token", /\bhf_[A-Za-z0-9]{34,}\b/],
  ["npm token", /\bnpm_[A-Za-z0-9]{36}\b/],
  ["Stripe live key", /\b(?:sk|rk)_live_[A-Za-z0-9]{24,}\b/],
  ["Slack token", /\bxox[abprs]-[A-Za-z0-9-]{10,}/],
  ["Google API key", /\bAIza[0-9A-Za-z_-]{35}\b/],
  ["private key block", /-----BEGIN (?:RSA |EC |OPENSSH |DSA |PGP |ENCRYPTED )?PRIVATE KEY( BLOCK)?-----/],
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
export const isFakeKey = (k) => FAKE_WORD.test(k) || new Set(k.slice(8)).size < 12;
/** A PEM header is real only when a base64 body line of 40 or more characters follows it. */
/** On the line itself, a body after an escaped newline (a key in a JSON string) is real too, and so is an encrypted
 *  block's Proc-Type line. */
const isFakePem = (lines, i) => !/PRIVATE KEY( BLOCK)?-----(?:\\r)?\\n[A-Za-z0-9+/=]{40,}/.test(lines[i]) && !/^([A-Za-z0-9+/=]{40,}|Proc-Type:.*)$/.test((lines[i + 1] ?? "").trim());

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

/** A private key block's body, what identifies it: the first base64 line of 40 or more characters after its header,
 *  escaped on the header's own line (a key in a JSON string) or on one of the lines below (past an encrypted block's
 *  headers). A header alone is not a key; "" when no body is found. */
const pemBody = (lines, i) => {
  const escaped = /PRIVATE KEY( BLOCK)?-----(?:\\r)?\\n([A-Za-z0-9+/=]{40,})/.exec(lines[i]);
  if (escaped) return escaped[2];
  return lines.slice(i + 1, i + 6).map((l) => l.trim()).find((l) => /^[A-Za-z0-9+/=]{40,}$/.test(l)) ?? "";
};
/** The real keys in lines[i]: every match of every shape that does not read as a fixture, as { kind, key }; a key
 *  block's `key` is its body. */
const keysIn = (lines, i) => SECRETS.flatMap(([kind, re]) => [...lines[i].matchAll(new RegExp(re.source, "g"))]
  .filter((m) => !(kind === "private key block" ? isFakePem(lines, i) : isFakeKey(m[0]))).map((m) => ({ kind, key: kind === "private key block" ? pemBody(lines, i) : m[0] })));

/** What a push (`plan`, from scripts/push-refs.mjs) would make public that must not be: one sentence per finding. A
 *  finding names the commit or tag, the file and the line, and never what the line holds. */
export function exposed(repo, plan) {
  const git = (args, input) => {
    const r = spawnSync("git", ["-C", repo, "-c", "core.quotePath=false", ...args], { encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true, input });
    if (r.status !== 0) throw new Error(`git ${args.join(" ")}: ${(r.stderr ?? "").trim()}`);
    return r.stdout;
  };
  // A key the pushed remote already holds (a test fixture the shapes take for real) is public already: not new. The key
  // goes to git on stdin, never on a command line.
  // Only the same whole credential counts: a held line holding the key with no key character either side. A key block
  // with no body found is never known.
  const known = (key) => {
    if (!key || plan.held.length === 0) return false;
    const r = spawnSync("git", ["-C", repo, "grep", "-h", "-F", "-f", "-", ...plan.held], { input: `${key}\n`, encoding: "utf8", maxBuffer: 1 << 28, windowsHide: true });
    const edge = /[A-Za-z0-9_+/=-]/;
    return r.status === 0 && r.stdout.split("\n").some((l) => {
      for (let at = l.indexOf(key); at !== -1; at = l.indexOf(key, at + 1)) if (!edge.test(l[at - 1] ?? "") && !edge.test(l[at + key.length] ?? "")) return true;
      return false;
    });
  };
  const out = [];
  /** `lines` are [{ n, text }]; names are read unless the file is one no_person leaves unread. */
  const check = (lines, where, names = true) => {
    const texts = lines.map((l) => l.text);
    lines.forEach(({ n, text }, i) => {
      for (const { kind } of keysIn(texts, i).filter((k) => !known(k.key))) out.push(`${kind} in ${where}, line ${n}`);
      if (names && namesPerson(text)) out.push(`a real name in ${where}, line ${n}`);
    });
  };
  const numbered = (text) => text.split("\n").map((t, i) => ({ n: i + 1, text: t }));
  for (const tag of plan.tags) check(numbered(git(["cat-file", "tag", tag]).split("\n\n").slice(1).join("\n\n")), `the message of tag ${tag.slice(0, 8)}`);
  for (const line of git(["rev-list", "--parents", ...plan.revs]).split("\n").filter(Boolean)) {
    const [sha, ...parents] = line.split(" ");
    const at = sha.slice(0, 8);
    // remerge shows a merge against two parents only: a merge of more is not read, so it is refused.
    if (parents.length > 2) throw new Error(`commit ${at} merges ${parents.length} branches at once, which this does not read: merge them one at a time`);
    check(numbered(git(["show", "-s", "--format=%B", sha])), `the message of commit ${at}`);
    // One prefix whatever the user's diff settings; a binary file or attribute read as text; a merge shows what its
    // resolution added.
    const diff = git(["show", "--format=", "-p", "-U0", "--text", "--no-color", "--no-ext-diff", "--no-textconv", "--diff-merges=remerge", "--src-prefix=a/", "--dst-prefix=b/", sha]);
    for (const file of diff.split(/^diff --git /m).slice(1)) {
      const [head] = file.split(/^@@/m);
      const added = [];
      let n = 0;
      for (const l of file.slice(head.length).split("\n")) {
        const h = /^@@ -\d+(?:,\d+)? \+(\d+)(?:,\d+)? @@/.exec(l);
        if (h) n = Number(h[1]);
        else if (l.startsWith("+")) added.push({ n: n++, text: l.slice(1) });
      }
      if (!added.length) continue;
      // git ends a name holding a space with a tab on this line.
      const name = /^\+\+\+ b\/(.*?)\t?$/m.exec(head)?.[1];
      // Fail closed: added lines whose file the diff does not name (a quoted name) are not passed unread.
      if (!name) throw new Error(`commit ${at}: added lines in a file the diff does not name`);
      check(added, `${name}, commit ${at}`, !unread(name));
    }
  }
  return out;
}

if (process.argv[1] && realpathSync(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const args = process.argv.slice(2);
  const repo = path.resolve(args.includes("--repo") ? args[args.indexOf("--repo") + 1] : process.cwd());
  const asJson = args.includes("--json");
  if (args.includes("--commits") || args.includes("--push")) {
    let found;
    try {
      const plan = args.includes("--push") ? pushPlan({ cwd: repo }) : { revs: [`${args[args.indexOf("--commits") + 1]}..HEAD`], tags: [], held: [] };
      if (!plan) { console.log("public: the push adds no commit"); process.exit(0); }
      found = exposed(repo, plan);
    } catch (e) { console.error(`public: could not read the pushed commits, so the push is refused: ${e.message}`); process.exit(1); }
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
