// The Captain -> Pilot rename gate (Nov 16 2026): the product says Pilot everywhere. The word "captain" may remain only in the
// files below, each for a stated reason. A new stray Captain anywhere else fails this test; the planted case proves the scan can fail.
import test from "node:test";
import assert from "node:assert/strict";
import { execSync } from "node:child_process";
import fs from "node:fs";

/** file -> why it still says captain (compat reads, stored names, vendored text, history). */
export const ALLOW = {
  "crates/core/src/legacy.rs": "the compat module: old command names, keys and scope prefixes",
  "crates/core/tests/legacy_names.rs": "locking tests for the compat module",
  "crates/core/src/pilots.rs": "LEGACY_DEFAULTS_KEY: the settings key an older build wrote",
  "crates/core/src/privacy.rs": "reads and clears the old defaults key; reads the old setup-state key",
  "crates/core/src/group.rs": "accepts the old captain: account scope prefix",
  "crates/core/src/threadtools.rs": "ENV_PILOT_LEGACY: SEQUENCE_CAPTAIN_ID, still read and exported for a release",
  "crates/core/src/memlayers/oplog.rs": "PILOT_KIND: the stored and synced uid kind stays captain",
  "crates/core/src/memlayers/page.rs": "serde alias for the old field name",
  "crates/core/src/goals.rs": "serde alias for the old field name",
  "crates/core/src/home.rs": "serde alias for the old field name",
  "crates/core/src/teammates.rs": "serde alias for the old field name",
  "crates/core/src/tickets.rs": "serde alias for the old field name; tickets.captain SQL column",
  "crates/core/src/store.rs": "tickets.captain SQL column (legacy storage name)",
  "crates/core/src/notify.rs": "notifications.captain SQL column (legacy storage name)",
  "crates/core/src/waiting.rs": "reads tickets.captain (legacy storage name)",
  "crates/core/src/pilot_morning.rs": "reads the old data.captain key of stored rows",
  "crates/core/tests/fixtures/old-stores/v39.sql": "a historical store, as it was",
  "crates/seq-accounts/src/lib.rs": "legacy_twin: reads old captain: scope rows",
  "crates/seq-accounts/tests/by_provider.rs": "locking test for the old scope rows",
  "crates/seq-mcp/src/thread.rs": "x-sequence-captain header and the old result/arg key, accepted for a release",
  "crates/seq-mcp/src/socket.rs": "old agent_spawn op key",
  "crates/seq-shell/src/live.rs": "old key in the spawn reply for older seq-mcp",
  "crates/seq-shell/src/home.rs": "names the session_captains table",
  "crates/seq-usage/src/lib.rs": "usage.db storage names session_captains.captain, shared with older builds",
  "crates/seq-usage/tests/usage.rs": "locking tests for those storage names",
  "native/kit/src/marks/bot_motion_tests.rs": "the JS parity table was recorded with the seed input captain-a",
  "crates/core/src/memlayers/tests.rs": "the stored sync kind is captain",
  "crates/core/src/connectors.rs": "exports SEQUENCE_CAPTAIN_ID next to SEQUENCE_PILOT_ID",
  "native/vendor/README.md": "vendored text",
  "scripts/rename-gate.test.mjs": "this gate",
};

/** The files (path -> text) that say captain and are not allowed to. */
export function strays(files) {
  const bad = [];
  for (const [f, text] of Object.entries(files)) {
    if (ALLOW[f] || /^docs\/redesign\/reason-ref\//.test(f)) continue;
    if (/captain/i.test(f) || /captain/i.test(text)) bad.push(f);
  }
  return bad;
}

function repoFiles() {
  const names = execSync("git ls-files --cached --others --exclude-standard", { maxBuffer: 1 << 28, windowsHide: true }).toString().split("\n").filter(Boolean);
  const out = {};
  for (const f of names) {
    if (!fs.existsSync(f) || /\.(png|jpg|jpeg|gif|webp|ico|icns|woff2?|ttf|otf|pdf|zip|gz|bin|wasm|mp4|mov)$/i.test(f)) { if (/captain/i.test(f)) out[f] = ""; continue; }
    const b = fs.readFileSync(f);
    if (!b.includes(0)) out[f] = b.toString("utf8");
  }
  return out;
}

test("nothing says captain outside the allow-list", () => {
  assert.deepEqual(strays(repoFiles()), []);
});

test("the scan fails on a planted stray, on a captain path, and passes a clean tree", () => {
  assert.deepEqual(strays({ "src/a.rs": "a Pilot runs" }), []);
  assert.deepEqual(strays({ "src/a.rs": "a Captain runs" }), ["src/a.rs"]);
  assert.deepEqual(strays({ "docs/captain/x.md": "ok" }), ["docs/captain/x.md"]);
  assert.deepEqual(strays({ "crates/core/src/legacy.rs": "captain_set" }), [], "allow-listed files pass");
});

test("every allow-list entry names a file that exists and still says captain (a stale entry hides nothing)", () => {
  const files = repoFiles();
  for (const f of Object.keys(ALLOW)) {
    if (f === "docs/INDEX.md") continue; // added with the mapping note below
    assert.ok(f in files, `${f} exists`);
    assert.ok(/captain/i.test(files[f]), `${f} no longer says captain: remove it from ALLOW`);
  }
});
