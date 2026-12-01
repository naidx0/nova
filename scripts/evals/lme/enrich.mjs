// Write-time enrichment, measured before it is built into the store: a cheap model (Haiku 5.5 by default) reads only the
// user's own turns of each question's history, session by session in batches, and writes a dated profile of what the
// user likes, dislikes, owns, uses, plans and their situation. The raw history is untouched; the profile is an extra
// layer the `profile` arm of answer.mjs pins above the excerpts. HydraDB does this at ingestion with "preference
// mapping"; here it runs on the person's own cheap model and is cached, so each session is read once.
//
//   node scripts/evals/lme/enrich.mjs <longmemeval_s.json> <questions.jsonl> --types single-session-preference --out profiles.jsonl
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { claude, pool } from "./answer.mjs";

// One batch: about 6,000 tokens of the user's words, so a question's history is a handful of calls.
export const BATCH_CHARS = 24000;

export const ENRICH = `Below are messages a user wrote to an assistant, grouped by the date of each chat. List what they reveal about the user that would help personalise future answers: what they like, dislike, prefer, own, use, have tried, are planning, and facts about their situation (work, home, family, health, routines, numbers they gave). One line each, "- [date] fact", in the user's own terms, most specific first. Skip questions with no fact about the user. No other text.`;

// The user's turns of one history as dated blocks, packed into batches of at most BATCH_CHARS.
export function batches(sessions, dates) {
  const out = [];
  let cur = "";
  sessions.forEach((s, i) => {
    const said = s.filter((t) => t.role === "user").map((t) => String(t.content).replace(/\s+/g, " ").trim()).filter(Boolean);
    if (!said.length) return;
    const block = `[${String(dates[i] ?? "").split(" ")[0]}]\n${said.map((x) => `- ${x.slice(0, 2000)}`).join("\n")}\n`;
    if (cur && cur.length + block.length > BATCH_CHARS) {
      out.push(cur);
      cur = "";
    }
    cur += block;
  });
  if (cur) out.push(cur);
  return out;
}

// The model's answer as profile lines `{date, text}`; anything that is not a "- [date] fact" line is dropped.
export function parse(text) {
  return String(text)
    .split("\n")
    .map((l) => /^\s*-\s*\[([^\]]*)\]\s*(.+?)\s*$/.exec(l))
    .filter(Boolean)
    .map((m) => ({ date: m[1].trim(), text: m[2] }));
}

async function main(argv) {
  const opt = (n, d) => (argv.includes(n) ? argv[argv.indexOf(n) + 1] : d);
  const types = opt("--types", "single-session-preference").split(",");
  const model = opt("--model", "claude-haiku-5-5");
  const out = opt("--out", "profiles.jsonl");
  const data = new Map(JSON.parse(fs.readFileSync(argv[0], "utf8")).map((q) => [q.question_id, q]));
  const ids = fs.readFileSync(argv[1], "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l))
    .filter((q) => types.includes("all") || types.includes(q.type)).map((q) => q.id);
  const done = new Set(fs.existsSync(out) ? fs.readFileSync(out, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l).id) : []);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "lme-enrich-"));
  let usd = 0;
  let n = 0;
  const todo = ids.filter((id) => !done.has(id));
  await pool(todo, Number(opt("--jobs", "6")), async (id) => {
    const q = data.get(id);
    const parts = batches(q.haystack_sessions, q.haystack_dates);
    const lines = [];
    for (const b of parts) {
      const a = await claude(model, `${ENRICH}\n\n${b}`, dir);
      usd += a.usd;
      lines.push(...parse(a.text));
    }
    fs.appendFileSync(out, JSON.stringify({ id, batches: parts.length, chars: parts.reduce((s, b) => s + b.length, 0), profile: lines }) + "\n");
    if (++n % 5 === 0) process.stderr.write(`lme-enrich: ${n}/${todo.length}, $${usd.toFixed(2)}\n`);
  });
  process.stderr.write(`lme-enrich: done ${n}, $${usd.toFixed(2)}\n`);
}

if (import.meta.url === `file://${process.argv[1]}`) main(process.argv.slice(2));
