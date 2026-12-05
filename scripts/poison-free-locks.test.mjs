import { test } from "node:test";
import assert from "node:assert/strict";
import { home, rewrite, subjectCrates } from "./poison-free-locks.mjs";

const SHELL = "crates/seq-shell/src/live.rs";
const CORE = "crates/core/src/inbox.rs";

test("a single import and every path move to sequence_core::sync; guards, comments and tokio's lock stay", () => {
  const before = [
    "use std::sync::Mutex;",
    "use std::sync::MutexGuard;",
    "use tokio::sync::Mutex as AMutex;",
    "static A: std::sync::Mutex<u8> = std::sync::Mutex::new(0);",
    "fn f(_: &::std::sync::RwLock<u8>, _: std::sync::RwLockReadGuard<'_, u8>) {}",
    "// std::sync::Mutex poisons",
    "let m = std::sync::Mutex::new(1); // not std::sync::Mutex",
  ].join("\n");
  const after = [
    "use sequence_core::sync::Mutex;",
    "use std::sync::MutexGuard;",
    "use tokio::sync::Mutex as AMutex;",
    "static A: sequence_core::sync::Mutex<u8> = sequence_core::sync::Mutex::new(0);",
    "fn f(_: &sequence_core::sync::RwLock<u8>, _: std::sync::RwLockReadGuard<'_, u8>) {}",
    "// std::sync::Mutex poisons",
    "let m = sequence_core::sync::Mutex::new(1); // not std::sync::Mutex",
  ].join("\n");
  assert.equal(rewrite(before, SHELL), after);
});

test("a group gives up its locks to a use line of their own, keeping its indent and visibility", () => {
  assert.equal(
    rewrite("use std::sync::{Arc, Mutex, OnceLock};\n", SHELL),
    "use std::sync::{Arc, OnceLock};\nuse sequence_core::sync::Mutex;\n",
  );
  assert.equal(rewrite("    use std::sync::{Arc, Mutex};\n", SHELL), "    use std::sync::Arc;\n    use sequence_core::sync::Mutex;\n");
  assert.equal(rewrite("pub(crate) use std::sync::{Mutex, RwLock};", SHELL), "pub(crate) use sequence_core::sync::{Mutex, RwLock};");
  assert.equal(
    rewrite("use std::sync::{\n    atomic::{AtomicBool, Ordering},\n    Arc, Mutex,\n};\nfn x() {}\n", SHELL),
    "use std::sync::{atomic::{AtomicBool, Ordering}, Arc};\nuse sequence_core::sync::Mutex;\nfn x() {}\n",
  );
  assert.equal(rewrite("use std::sync::{Arc, MutexGuard};\n", SHELL), "use std::sync::{Arc, MutexGuard};\n");
  assert.equal(
    rewrite("type Shared = (std::sync::Mutex<u8>, std::sync::Condvar);\nuse std::sync::{Arc, Condvar};\n", SHELL),
    "type Shared = (sequence_core::sync::Mutex<u8>, sequence_core::sync::Condvar);\nuse std::sync::Arc;\nuse sequence_core::sync::Condvar;\n",
  );
});

test("core's own src names crate::sync; its tests and every other crate name sequence_core::sync", () => {
  assert.equal(home(CORE), "crate::sync");
  assert.equal(home("crates/core/tests/inbox.rs"), "sequence_core::sync");
  assert.equal(home(SHELL), "sequence_core::sync");
  assert.equal(rewrite("use std::sync::{Arc, Mutex};", CORE), "use std::sync::Arc;\nuse crate::sync::Mutex;");
  assert.equal(rewrite("let s: ::std::sync::Mutex<u8>;", CORE), "let s: crate::sync::Mutex<u8>;");
});

test("a second run changes nothing", () => {
  const once = rewrite("use std::sync::{Arc, Mutex};\nstatic B: std::sync::RwLock<u8> = std::sync::RwLock::new(0);\n", SHELL);
  assert.equal(rewrite(once, SHELL), once);
});

test("the crate set is read from the Cargo files", () => {
  const crates = subjectCrates();
  for (const c of ["crates/core", "crates/seq-mcp", "crates/seq-providers", "crates/seq-shell", "native/data"]) {
    assert.ok(crates.includes(c), `${c} in ${crates}`);
  }
  // seq-relay and the native scenes name core's crates only under [dev-dependencies], so their src cannot use them.
  for (const c of ["crates/seq-guards", "crates/seq-relay", "crates/seq-usage", "native/scenes"]) {
    assert.ok(!crates.includes(c), `${c} not in ${crates}`);
  }
});
