// Known flaky tests (scripts/flaky.json): which failures of a step may be retried once, and how. Pure helpers, tested in
// scripts/flaky.test.mjs; verify.mjs runs the retries. A listed open test that fails is run again alone; a pass on that retry is
// reported as flaky, a second failure fails. A failure not listed, a resolved entry, or a log whose failures cannot all be named
// is never retried: the step stays failed.
// Ticket 97, quarantine: an entry with status "quarantined" (name, ticket, date) is not retried and does not block: verify leaves it
// out of the blocking test step and runs it in a step of its own that reports a failure and never fails the gate.
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

export const FLAKY_FILE = "scripts/flaky.json";
/** An open entry lives this many days from its date. Longer needs a `renewed` reason on the entry. */
export const EXPIRY_DAYS = 7;

const DAY = 86400000;
const parseDay = (s) => Date.parse(`${s}T00:00:00Z`);
/** date + days, as YYYY-MM-DD (UTC, so no timezone or daylight-saving shift). */
export const addDays = (date, days) => new Date(parseDay(date) + days * DAY).toISOString().slice(0, 10);
/** Today as YYYY-MM-DD (UTC). Every check takes `today` as an argument so tests never read the clock. */
export const todayUtc = () => new Date().toISOString().slice(0, 10);
/** An open entry is expired once `today` is past its `expires` day (the expiry day itself still counts). */
export const isExpired = (e, today) => e?.status === "open" && typeof e.expires === "string" && today > e.expires;
export const expiredEntries = (entries, today) => entries.filter((e) => isExpired(e, today));

/** Problems with the list (each entry needs kind, name, reason, owner, a date, a status; resolved needs `fixed`; open needs `expires`). */
export function validate(json) {
  const out = [];
  if (!json || !Array.isArray(json.tests)) return ["no tests array"];
  json.tests.forEach((e, i) => {
    const at = `entry ${i + 1} (${e?.name ?? "no name"})`;
    if (!["node", "cargo"].includes(e?.kind)) out.push(`${at}: kind is node or cargo`);
    for (const k of ["name", "reason", "owner", "date", "status"]) if (typeof e?.[k] !== "string" || !e[k].trim()) out.push(`${at}: ${k} is missing`);
    if (e?.date && !/^\d{4}-\d{2}-\d{2}$/.test(e.date)) out.push(`${at}: date is YYYY-MM-DD`);
    if (e?.status && !["open", "resolved", "quarantined"].includes(e.status)) out.push(`${at}: status is open or resolved (or quarantined)`);
    if (e?.status === "quarantined" && (e.ticket === undefined || e.ticket === null || !String(e.ticket).trim())) out.push(`${at}: ticket is missing (the ticket that fixes it)`);
    if (e?.status === "open") {
      if (typeof e.expires !== "string" || !e.expires.trim()) out.push(`${at}: expires is missing (date + ${EXPIRY_DAYS} days)`);
      else if (!/^\d{4}-\d{2}-\d{2}$/.test(e.expires)) out.push(`${at}: expires is YYYY-MM-DD`);
      else if (/^\d{4}-\d{2}-\d{2}$/.test(e.date ?? "")) {
        if (e.expires < e.date) out.push(`${at}: expires is before its date`);
        else if (e.expires > addDays(e.date, EXPIRY_DAYS) && !(typeof e.renewed === "string" && e.renewed.trim())) out.push(`${at}: expires is more than ${EXPIRY_DAYS} days after its date: renewed names the reason`);
      }
    }
    if (e?.status === "resolved" && !e.fixed) out.push(`${at}: a resolved entry names the commit that fixed it (fixed)`);
    if (e?.kind === "node" && !e.file) out.push(`${at}: a node entry names its file`);
    if (e?.kind === "cargo" && !e.package) out.push(`${at}: a cargo entry names its package`);
  });
  return out;
}

/** The open entries of the list at `root` (none when the file is missing; a malformed list throws, so it cannot hide a failure). */
export function openEntries(root) {
  const f = path.join(root, FLAKY_FILE);
  if (!fs.existsSync(f)) return [];
  const json = JSON.parse(fs.readFileSync(f, "utf8"));
  const bad = validate(json);
  if (bad.length) throw new Error(`${FLAKY_FILE}: ${bad.join("; ")}`);
  return json.tests.filter((e) => e.status === "open");
}

/** The quarantined entries of the list at `root` (none when the file is missing; a malformed list throws). */
export function quarantinedEntries(root) {
  const f = path.join(root, FLAKY_FILE);
  if (!fs.existsSync(f)) return [];
  const json = JSON.parse(fs.readFileSync(f, "utf8"));
  const bad = validate(json);
  if (bad.length) throw new Error(`${FLAKY_FILE}: ${bad.join("; ")}`);
  return json.tests.filter((e) => e.status === "quarantined");
}

/** node --test (spec reporter) failures: [{ file, name }] from the "failing tests:" summary ("test at <file>:<line>:<col>", then "✖ <name> (<ms>)"). */
export function failedNodeTests(log) {
  const out = [], lines = log.split(/\r?\n/);
  const start = lines.findIndex((l) => /^✖ failing tests:/.test(l));
  if (start < 0) return out;
  for (let i = start + 1; i < lines.length; i++) {
    const at = lines[i].match(/^test at (.+?):\d+:\d+$/);
    if (!at) continue;
    const name = (lines[i + 1] ?? "").match(/^✖ (.*) \([\d.]+m?s\)$/);
    if (name) out.push({ file: at[1].replaceAll("\\", "/"), name: name[1] });
  }
  return out;
}

/**
 * Split failures into the listed open entries to retry, the listed entries that have expired (never retried: `expired`) and the rest
 * (`real`). Quarantined entries are taken out first (splitQuarantined). Node failures match on file and name; cargo on the name. `today` is YYYY-MM-DD; it defaults to the clock.
 */
export function retryPlan(failures, entries, kind, today = todayUtc()) {
  const retry = [], real = [], expired = [];
  for (const f of failures) {
    const e = entries.find((x) => x.kind === kind && x.name === f.name && (kind !== "node" || x.file === f.file));
    if (!e) real.push(f);
    else if (isExpired(e, today)) { if (!expired.includes(e)) expired.push(e); }
    else if (!retry.includes(e)) retry.push(e);
  }
  return { retry, real, expired };
}

/**
 * Failures that name a quarantined entry (same kind, name and, for node, file) and the failures left. Quarantined entries are never
 * retried and never block; everything else goes on to retryPlan.
 */
export function splitQuarantined(failures, entries, kind) {
  const quarantined = [], rest = [];
  for (const f of failures) {
    const e = entries.find((x) => x.status === "quarantined" && x.kind === kind && x.name === f.name && (kind !== "node" || x.file === f.file));
    if (e) { if (!quarantined.includes(e)) quarantined.push(e); } else rest.push(f);
  }
  return { quarantined, rest };
}

/** A --test-name-pattern that matches exactly this name. */
export const namePattern = (name) => `^${name.replace(/[.*+?^${}()|[\]\\/]/g, "\\$&")}$`;

// The nightly's check: `node scripts/flaky.mjs` exits 1 when an open entry has expired (fix the test or renew the entry with a reason).
if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) {
  const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
  const old = expiredEntries(openEntries(root), todayUtc());
  for (const e of old) console.log(`expired flaky: ${e.name} (${e.owner}, expired ${e.expires}): fix or renew with a reason`);
  console.log(old.length ? `${old.length} expired flaky entries` : "no expired flaky entries");
  for (const e of quarantinedEntries(root)) console.log(`quarantined: ${e.name} (ticket ${e.ticket}, since ${e.date})`);
  process.exitCode = old.length ? 1 : 0;
}
