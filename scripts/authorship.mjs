#!/usr/bin/env node
// A commit on this repo is the maintainer's alone: no co-author trailer, no agent attribution line, no agent as the author
// (agent trailers and agent-authored commits reached main while the rule lived only in AGENTS.md). The commit-msg hook
// (scripts/hooks/commit-msg) refuses one when it is written; the pre-push step (hk.pkl) still checks every new commit.
//   node scripts/authorship.mjs msg <file>     exit 1 when the commit being made has a trailer or an agent author
//   node scripts/authorship.mjs check <base>   exit 1 listing each bad commit in <base>..HEAD
//   node scripts/authorship.mjs check --push   the same for the commits a push adds (scripts/push-refs.mjs pushPlan)
//   node scripts/authorship.mjs fix <base>     rewrites the bad unpushed commits in place: same trees, same merges
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

/** An agent or bot identity, as seen on main: Devin's integration, Cursor Agent, placeholder domains, any [bot]. */
export const BOT = /devin|cursor ?agent|cursoragent|claude|codex|copilot|\[bot\]|@example\.(com|org)\b/i;

const agentLine = (l) => /^\s*co-authored-by:/i.test(l) || /^\W*generated (with|by) \[?(devin|claude|cursor|codex)/i.test(l);

/** The message without its co-author trailers and agent attribution lines ("Generated with [Devin](...)"). */
export const strip = (msg) => msg.split("\n").filter((l) => !agentLine(l)).join("\n").replace(/\n+$/, "\n");

/** What is wrong with one commit, or null. */
export function problem({ author, message }) {
  const why = [];
  if (BOT.test(author)) why.push(`authored by ${author}`);
  if (message.split("\n").some(agentLine)) why.push("a co-author or agent attribution line");
  return why.length ? why.join(" and ") : null;
}

const git = (args, opts = {}) => spawnSync("git", args, { encoding: "utf8", windowsHide: true, ...opts });

/** The commits in base..HEAD as { sha, author, message }; `base` may instead be rev-list arguments (an array). */
export function commits(base, cwd = process.cwd()) {
  const revs = Array.isArray(base) ? base : [`${base}..HEAD`];
  const r = git(["log", "--format=%H%x1f%an <%ae>%x1f%B%x1e", ...revs], { cwd });
  if (r.status !== 0) throw new Error(`git log ${revs.join(" ")}: ${r.stderr.trim()}`);
  return r.stdout.split("\x1e").map((x) => x.replace(/^\n/, "")).filter(Boolean).map((x) => { const [sha, author, message] = x.split("\x1f"); return { sha, author, message }; });
}

/** The current author identity ("Name <email>"), as the commit being made will carry it. */
const authorIdent = (cwd) => git(["var", "GIT_AUTHOR_IDENT"], { cwd }).stdout.trim().replace(/ \d+ [+-]\d{4}$/, "");

/** The commit-msg check: what is wrong with the commit about to be made, as lines to print, or []. Comment lines are git's own. */
export function msgProblems(text, author) {
  const message = text.split("\n").filter((l) => !l.startsWith("#")).join("\n");
  const why = [];
  const lines = message.split("\n").filter(agentLine);
  if (lines.length) why.push(`a co-author or agent attribution line: ${lines.map((l) => l.trim()).join(" | ")}`);
  if (BOT.test(author)) why.push(`authored by ${author}: set user.name and user.email to the maintainer's (git config) and unset GIT_AUTHOR_NAME/GIT_AUTHOR_EMAIL`);
  return why;
}

/**
 * Rewrite the bad commits of base..HEAD and their descendants with `git commit-tree`: each keeps its tree, its parents outside the
 * range (main's commits a merge brought in stay as they are) and its merges. A bad commit already on a remote is refused.
 */
export function fix(base, cwd = process.cwd()) {
  const run = (args, opts = {}) => { const r = git(args, { cwd, ...opts }); if (r.status !== 0) throw new Error(`git ${args.join(" ")}: ${r.stderr.trim()}`); return r.stdout; };
  const all = commits(base, cwd), byId = new Map(all.map((c) => [c.sha, c]));
  const bad = all.filter((c) => problem(c));
  if (!bad.length) return { rewritten: 0 };
  const published = bad.map((c) => [c, run(["branch", "-r", "--contains", c.sha, "--format=%(refname:short)"]).trim().split("\n").filter(Boolean)]).filter(([, on]) => on.length);
  if (published.length) {
    const lines = published.map(([c, on]) => `authorship: ${c.sha.slice(0, 9)} has ${problem(c)} and is already on ${on.join(", ")}`);
    throw Object.assign(new Error(`${lines.join("\n")}\nA pushed commit is not rewritten here: ask the maintainer how to land it (a new branch from main with the work re-committed).`), { refused: true });
  }
  const me = authorIdent(cwd).match(/^(.*) <(.*)>$/) ?? [];
  const map = new Map();
  let rewritten = 0;
  for (const line of run(["rev-list", "--reverse", "--topo-order", "--parents", `${base}..HEAD`]).trim().split("\n")) {
    const [sha, ...parents] = line.split(" "), c = byId.get(sha), wrong = problem(c);
    const mapped = parents.map((p) => map.get(p) ?? p);
    if (!wrong && mapped.every((p, i) => p === parents[i])) { map.set(sha, sha); continue; }
    const [name, email, date] = run(["log", "-1", "--format=%an%x00%ae%x00%ad", "--date=raw", sha]).replace(/\n$/, "").split("\0");
    const agent = BOT.test(`${name} <${email}>`);
    const env = { ...process.env, GIT_AUTHOR_NAME: agent ? me[1] : name, GIT_AUTHOR_EMAIL: agent ? me[2] : email, GIT_AUTHOR_DATE: date };
    const tree = run(["rev-parse", `${sha}^{tree}`]).trim();
    map.set(sha, run(["commit-tree", tree, ...mapped.flatMap((p) => ["-p", p]), "-F", "-"], { env, input: wrong ? strip(c.message) : c.message }).trim());
    rewritten++;
  }
  const head = run(["rev-parse", "HEAD"]).trim();
  run(["update-ref", "-m", "authorship fix", "HEAD", map.get(head), head]);
  return { rewritten, head: map.get(head) };
}

// Real paths: on macOS /var is a link to /private/var.
if (process.argv[1] && import.meta.url === pathToFileURL(fs.realpathSync(path.resolve(process.argv[1]))).href) {
  const [cmd, base] = process.argv.slice(2);
  if (cmd === "msg") {
    const why = msgProblems(fs.readFileSync(base, "utf8"), authorIdent());
    if (!why.length) process.exit(0);
    for (const w of why) console.error(`authorship: this commit has ${w}`);
    console.error(`Commits are the maintainer's alone, with no co-author or agent line. Drop it and commit again; your message is kept: git commit -e -F ${path.resolve(base)}`);
    process.exit(1);
  }
  if (!["check", "fix"].includes(cmd) || !base) { console.error("usage: node scripts/authorship.mjs msg <file> | check <base> | fix <base>"); process.exit(64); }
  if (cmd === "check") {
    // Imported here: the commit-msg hook runs this file alone, without its neighbours.
    let revs = base;
    if (base === "--push") {
      try { revs = (await import("./push-refs.mjs")).pushPlan()?.revs; } catch (e) { console.error(`authorship: the push is refused: ${e.message}`); process.exit(1); }
      if (!revs) { console.log("authorship: the push adds no commit"); process.exit(0); }
    }
    const bad = commits(revs).map((c) => ({ ...c, why: problem(c) })).filter((c) => c.why);
    if (!bad.length) { console.log("authorship: every new commit is the maintainer's"); process.exit(0); }
    for (const c of bad) console.error(`authorship: ${c.sha.slice(0, 9)} has ${c.why}`);
    console.error(`Commits are authored by the maintainer with no co-author trailer. Fix the unpushed commits: node scripts/authorship.mjs fix ${base === "--push" ? "<base>" : base}`);
    process.exit(1);
  }
  try {
    const r = fix(base);
    console.log(r.rewritten ? `authorship: rewrote ${r.rewritten} commit(s); HEAD is ${r.head.slice(0, 9)}, same tree` : "authorship: nothing to fix");
  } catch (e) { console.error(e.refused ? e.message : `authorship fix: ${e.message}`); process.exit(1); }
}
