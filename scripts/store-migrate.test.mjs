import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import test from "node:test";

function checkPin(store, migration) {
  const version = store.match(/^pub\(crate\) const SCHEMA_VERSION:\s*i64\s*=\s*(\d+)\s*;/m);
  const pin = migration.match(/^\s*assert_eq!\(\s*current_schema_version\(\)\s*,\s*(\d+)\s*,?\s*\);/m);
  assert.ok(version, "Missing SCHEMA_VERSION in store.rs");
  assert.ok(pin, "Missing current_schema_version() pin in store_migrate.rs");
  assert.equal(pin[1], version[1], "Stale store_migrate.rs pin. Update the pin and migration history with SCHEMA_VERSION.");
}

test("the migration pin tracks the store schema", () => {
  checkPin(readFileSync("crates/core/src/store.rs", "utf8"), readFileSync("crates/core/tests/store_migrate.rs", "utf8"));
});

test("the pin check rejects stale or missing versions", () => {
  const store = "pub(crate) const SCHEMA_VERSION: i64 = 2;";
  const pin = "assert_eq!(current_schema_version(), 2);";
  checkPin(store, pin);
  assert.throws(() => checkPin(store, pin.replace("2", "1")), /stale/i);
  assert.throws(() => checkPin("", pin), /Missing SCHEMA_VERSION/);
  assert.throws(() => checkPin(store, ""), /Missing current_schema_version/);
});
