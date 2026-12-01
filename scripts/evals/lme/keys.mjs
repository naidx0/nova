// Fact keys at save time: a model writes each stored round's search words (the facts it states, in the words a later
// question might use) into the entry's aliases, which the full-text index ranks at twice the text's weight
// (memlayers.rs: bm25(mem_fts, 5.0, 1.0, 2.0) over topic, text, aliases). The LongMemEval paper's "fact-augmented key
// expansion", applied to Nova's store. Copies each sampled question's kept store (`longmemeval --keep`) and keys the
// copy, so the runner can rank both and compare:
//
//   node scripts/evals/lme/keys.mjs <longmemeval_s_cleaned.json> <kept dir> <out dir> [--stride 10] [--offset 0]
//   longmemeval <json> --stride 10 --keep <out dir> [--embed cache]   (against the same run on <kept dir>)
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { DatabaseSync } from "node:sqlite";
import { claude, pool } from "./answer.mjs";

export const BATCH = 20;
export const ROUND_MAX = 1200;

export function keyPrompt(texts) {
  return `Below are numbered excerpts from a person's chats with an assistant. For each one, write 6 to 12 search words that a later question about the person might use to find it: the facts it states about them (what they did, have, prefer, plan or changed, with names, numbers and places), the category words for those (for example "pet" for a dog's name), and synonyms. Words only, no sentences. Reply with exactly one line per excerpt, as "<number>: words", and nothing else.\n\n${texts
    .map((t, i) => `${i + 1}. ${String(t).replace(/\s+/g, " ").slice(0, ROUND_MAX)}`)
    .join("\n\n")}`;
}

export function parseKeys(text, n) {
  const out = new Array(n).fill("");
  for (const m of String(text).matchAll(/^\s*(\d+)\s*[:.)]\s*(.+)$/gm)) {
    const k = Number(m[1]);
    if (k >= 1 && k <= n) out[k - 1] = m[2].replace(/[^\p{L}\p{N}\s'-]/gu, " ").replace(/\s+/g, " ").trim();
  }
  return out;
}

async function main(argv) {
  const opt = (n, d) => (argv.includes(n) ? argv[argv.indexOf(n) + 1] : d);
  const [file, kept, outDir] = argv;
  const stride = Number(opt("--stride", "10"));
  const offset = Number(opt("--offset", "0"));
  const model = opt("--model", "claude-haiku-5-5");
  const ids = JSON.parse(fs.readFileSync(file, "utf8"))
    .map((q) => q.question_id)
    .filter((_, i) => i >= offset && (i - offset) % stride === 0);
  fs.mkdirSync(outDir, { recursive: true });
  const dir = fs.mkdtempSync(`${os.tmpdir()}/lme-keys-`);
  let usd = 0;
  let done = 0;
  let empty = 0;
  for (const id of ids) {
    const to = path.join(outDir, `${id}.db`);
    // VACUUM INTO reads through any write-ahead log a plain file copy would miss.
    if (!fs.existsSync(to)) {
      const src = new DatabaseSync(path.join(kept, `${id}.db`));
      src.exec(`VACUUM INTO '${to.replaceAll("'", "''")}'`);
      src.close();
    }
  }
  const jobs = [];
  for (const id of ids) {
    const db = new DatabaseSync(path.join(outDir, `${id}.db`));
    const rows = db.prepare("SELECT id, text FROM mem_entries WHERE aliases = '' OR aliases IS NULL ORDER BY id").all();
    db.close();
    for (let i = 0; i < rows.length; i += BATCH) jobs.push({ id, rows: rows.slice(i, i + BATCH) });
  }
  process.stderr.write(`lme-keys: ${ids.length} stores, ${jobs.length} batches\n`);
  await pool(jobs, Number(opt("--jobs", "8")), async ({ id, rows }) => {
    const r = await claude(model, keyPrompt(rows.map((x) => x.text)), dir);
    usd += r.usd;
    const keys = parseKeys(r.text, rows.length);
    const db = new DatabaseSync(path.join(outDir, `${id}.db`));
    db.exec("PRAGMA busy_timeout = 10000");
    const up = db.prepare("UPDATE mem_entries SET aliases = ?1 WHERE id = ?2");
    rows.forEach((x, i) => (keys[i] ? up.run(keys[i], x.id) : empty++));
    db.close();
    if (++done % 50 === 0) process.stderr.write(`lme-keys: ${done}/${jobs.length}, $${usd.toFixed(2)}\n`);
  });
  console.log(JSON.stringify({ model, stores: ids.length, batches: jobs.length, unkeyed: empty, usd: Number(usd.toFixed(3)) }));
}

if (import.meta.url === `file://${process.argv[1]}`) main(process.argv.slice(2));
