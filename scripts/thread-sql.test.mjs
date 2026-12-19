// Thread visibility belongs to Store. Existing SQL is pinned per source file, so a second
// query in a file that already reads chats must pass the same check as a new module.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { execFileSync } from "node:child_process";
import { readFileSync } from "node:fs";
import test from "node:test";

const existing = {
  "crates/core/src/activity.rs": "0851d91666be4f0a",
  "crates/core/src/asks.rs": "44b0f758deeded82",
  "crates/core/src/canvas.rs": "15f85bf232e2c98a",
  "crates/core/src/compact.rs": "7913269a829b16ab",
  "crates/core/src/context_handoff.rs": "3f583c1d95106b3d",
  "crates/core/src/docs.rs": "32aa7170b1d375fc",
  "crates/core/src/goals.rs": "ff66f0cbb0ab2384",
  "crates/core/src/groupchat.rs": "b250122f545913a3",
  "crates/core/src/home.rs": "f016851438a77f58",
  "crates/core/src/homeapi.rs": "500ce77d475d9175",
  "crates/core/src/inbox.rs": "66917aa638c2ac8b",
  "crates/core/src/library.rs": "0506509065e2590a",
  "crates/core/src/limits.rs": "c24712b8707d8a9f",
  "crates/core/src/location.rs": "fb802d47b3ca8951",
  "crates/core/src/matememory.rs": "d32be29fe77925bf",
  "crates/core/src/memfacts.rs": "85a53f4e9752bc9e",
  "crates/core/src/memlayers.rs": "bac0f8fef6a14948",
  // The reply-binding triggers there split a reply where the declared phase changes (CORE-API, Reply phase), reading
  // past undeclared pieces only as far as the previous completion mark. The new names replace the old triggers.
  "crates/core/src/memlayers/oplog.rs": "93d7f790ba3f9cbe",
  "crates/core/src/memlayers/oplog/sweep_tests.rs": "29f814c3c378b856",
  "crates/core/src/memlayers/oplog/threads_tests.rs": "c5f9ff431cc740ac",
  "crates/core/src/memlayers/oplog/uid_tests.rs": "1565c6c608821dba",
  "crates/core/src/memlayers/requests.rs": "cd62d716ebc1099a",
  "crates/core/src/memlayers/tests.rs": "e5ab5f216d68624b",
  "crates/core/src/notify.rs": "07a4333eb5815c52",
  "crates/core/src/people.rs": "ec3eda83410e9d3b",
  "crates/core/src/pilot_morning.rs": "090c7335d5fd2aa1",
  "crates/core/src/pilots.rs": "e74262b9085d65c9",
  "crates/core/src/places.rs": "919ec5a6ba23e7d4",
  "crates/core/src/privacy.rs": "a066541f63a515a7",
  "crates/core/src/proofdb.rs": "969240ec9e0806d4",
  "crates/core/src/rooms.rs": "8a82766d010745be",
  "crates/core/src/runs.rs": "36989ede13408084",
  "crates/core/src/sandboxes.rs": "f0bce5a3760423f0",
  "crates/core/src/search.rs": "dcdd9eba46de65aa",
  "crates/core/src/sessions.rs": "92de8fb53272ef10",
  "crates/core/src/settingstools.rs": "af8d5ab2ac990055",
  "crates/core/src/team.rs": "417df343cae0f9f5",
  "crates/core/src/teamfile.rs": "e82891779783b89c",
  "crates/core/src/teammates.rs": "973bef4642ba1ebf",
  "crates/core/src/threadtools.rs": "787bf02e8408235c",
  "crates/core/src/turnqueue.rs": "8b4e7424ead8062f",
  "crates/core/src/unread.rs": "3344dcc478937147",
  "crates/core/src/waiting.rs": "f06ccaffa4fe1560",
  "crates/core/src/workspace_metrics.rs": "99e7072a188a5f20",
  "crates/core/src/workspace_rules.rs": "4af07b4cc66e7812",
  "crates/core/src/workspaces.rs": "6dd5cdadfea05229",
  "crates/core/tests/backend_round2.rs": "822719dbd7fb99a9",
  "crates/core/tests/fold_lock.rs": "174f4134449125a3",
  "crates/core/tests/history_import.rs": "400d2be997c85317",
  "crates/core/tests/memory_facts.rs": "da93cf1cc11ebc10",
  "crates/core/tests/memory_project_scope.rs": "ee55ccffb3a358de",
  "crates/core/tests/oplog_backlog.rs": "f88f38fea17bccde",
  "crates/core/tests/project_sessions.rs": "ae9760ba0dcad5ec",
  "crates/core/tests/reply_fold_time.rs": "a2cea5bc316710d4",
  "crates/core/tests/rev1100.rs": "573fa97607f302f3",
  "crates/core/tests/rev1142.rs": "13a5022739eeb2ac",
  "crates/core/tests/rev1159.rs": "1d41ec03e3228416",
  "crates/core/tests/review_ui_contract.rs": "2069dfb7fe18005e",
  "crates/core/tests/review_ux_rust.rs": "0e40a84c5a55d917",
  "crates/core/tests/settle_orphans.rs": "2c236650d0a0c9be",
  "crates/core/tests/thread_status_guard.rs": "bf8136bd13c6b471",
  "crates/core/tests/topics.rs": "aa9ddd2251ea4efb",
  "crates/seq-shell/src/routines.rs": "fa556cff8f221157",
  "crates/seq-shell/tests/context_handoff.rs": "37a31df90c6417b9",
  "crates/seq-shell/tests/team_file.rs": "6869d16656776812"
};

function queries(file, source) {
  if (file === "crates/core/src/store.rs") return [];
  // Rust string literals, including multiline and raw SQL. Skip comments and quote chars.
  const literals = /\/\/[^\n]*|\/\*[\s\S]*?\*\/|'"'|r(#+)"([\s\S]*?)"\1|"((?:\\[\s\S]|[^"\\])*)"/g;
  const tables = /\b(?:from|join|into|update(?: or \w+)?|table(?: if (?:not )?exists)?|references) (?:main\.)?(?:threads|messages)\b/i;
  const sql = [];
  for (const [, , raw, quoted] of source.matchAll(literals)) {
    const text = raw ?? quoted;
    if (!text) continue;
    const normalized = text.replaceAll(/\\\r?\n/g, " ").replaceAll(/\s+/g, " ").trim();
    if (tables.test(normalized.replaceAll(/[\\'"\x60\[\]]/g, ""))) sql.push(normalized);
  }
  return sql.sort();
}

test("new thread SQL stays in the store", () => {
  const files = execFileSync("git", ["ls-files", "-z", "crates/**/*.rs"], { encoding: "utf8", windowsHide: true }).split("\0").filter(Boolean);
  const found = {};
  for (const file of files) {
    const sql = queries(file, readFileSync(file, "utf8"));
    if (sql.length) found[file] = createHash("sha256").update(JSON.stringify(sql)).digest("hex").slice(0, 16);
  }
  assert.ok(Object.keys(found).length > 0);
  assert.deepEqual(found, existing, "Move new SQL over threads or messages into crates/core/src/store.rs");
});

test("the SQL guard catches a second query and allows the store and unrelated tables", () => {
  const file = "crates/core/src/other.rs";
  const sql = '"SELECT * FROM threads"; "SELECT body FROM\n messages";';
  assert.equal(queries(file, sql).length, 2);
  assert.equal(queries(file, '"UPDATE messages SET body=?1"').length, 1);
  assert.equal(queries(file, '"SELECT * FROM users JOIN main.threads t ON t.id=?1"').length, 1);
  assert.equal(queries(file, 'r#"SELECT * FROM "messages""#').length, 1);
  assert.deepEqual(queries(file, '// Read from threads here.\n"SELECT * FROM teams"'), []);
  assert.deepEqual(queries("crates/core/src/store.rs", sql), []);
  assert.deepEqual(queries(file, '"SELECT * FROM thread_messages"'), []);
});
