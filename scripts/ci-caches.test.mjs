// Run: node --test scripts/ci-caches.test.mjs
// scripts/ci-caches.mjs: of each target-dir family and each rust-cache registry family main keeps the newest entry, and
// nothing else is ever deleted.
import test from "node:test";
import assert from "node:assert/strict";
import { stale, MAIN } from "./ci-caches.mjs";

const c = (id, key, created_at, ref = MAIN) => ({ id, key, ref, created_at, size_in_bytes: 1 << 30 });
const LOCK = "677613f0d4f67f487f880603f226041fc08236d84049e4a76ccbc48ca3e059c4";

test("of each target-dir family on main, all but the newest entry is stale", () => {
  const caches = [
    c(1, `electron-Windows-${LOCK}-46766845137-1`, "2026-12-01T23:33:39Z"),
    c(2, `electron-Windows-${LOCK}-46771242171-1`, "2026-12-01T23:49:22Z"),
    c(3, `electron-Windows-${LOCK}-46771242171-2`, "2026-12-01T23:59:00Z"),
    c(4, `rust-Linux-98d7-46766845137-1`, "2026-12-01T23:15:18Z"),
    c(5, `rust-Linux-98d7-46771242171-1`, "2026-12-01T23:40:32Z"),
    c(6, `rust-macos-98d7-46766845137-1`, "2026-12-01T23:17:36Z"),
    c(7, `electron-macOS-${LOCK}-46766845137-1`, "2026-12-01T23:32:07Z"),
    // Another lock file is another family: its dependencies differ.
    c(8, `electron-macOS-0000-46700000000-1`, "2026-11-30T10:00:00Z"),
  ];
  assert.deepEqual(stale(caches).map((x) => x.id).sort(), [1, 2, 4]);
  assert.deepEqual(stale([...caches].reverse()).map((x) => x.id).sort(), [1, 2, 4], "whatever order GitHub lists them in");
  assert.deepEqual(stale([]), []);
});

test("planted: a pull request's entries and any other key are never stale", () => {
  const keep = [
    c(1, `electron-Windows-${LOCK}-46769743297-1`, "2026-12-01T23:47:17Z", "refs/pull/42/merge"),
    c(2, `electron-Windows-${LOCK}-46769743297-2`, "2026-12-01T23:48:17Z", "refs/pull/42/merge"),
    c(3, "v0-rust-lint-Linux-x64-0c0b627b-32521bff", "2026-12-01T17:49:29Z", "refs/pull/42/merge"),
    c(4, "v0-rust-lint-Linux-x64-148a8ee9-32521bff", "2026-12-01T23:11:19Z", "refs/pull/42/merge"),
    c(12, "v0-rust-lint-Linux-x64-no-hashes", "2026-12-01T10:00:00Z"),
    c(13, "v0-rust-lint-Linux-x64-no-hashes", "2026-12-01T11:00:00Z"),
    c(5, "gitleaks-cache-8.30.1-linux-x64", "2026-12-01T17:46:03Z"),
    c(6, "electron-Windows-no-run-id", "2026-12-01T10:00:00Z"),
    c(7, "electron-Windows-no-run-id", "2026-12-01T11:00:00Z"),
    c(8, `other-Linux-${LOCK}-1-1`, "2026-12-01T10:00:00Z"),
    c(9, `other-Linux-${LOCK}-2-1`, "2026-12-01T11:00:00Z"),
  ];
  assert.deepEqual(stale(keep), []);
  // And beside them, main's own duplicates still go.
  const both = [...keep, c(10, `rust-Linux-98d7-1-1`, "2026-12-01T10:00:00Z"), c(11, `rust-Linux-98d7-2-1`, "2026-12-01T11:00:00Z")];
  assert.deepEqual(stale(both).map((x) => x.id), [10]);
});

// Nothing saves a GPUI app target any more (the native/ workspace is gone): main's entries of every `native-` family go, the
// newest too. The Electron desktop's targets (`electron-`) and the root workspace's (`rust-`) are kept as before.
test("main keeps no target of the retired native app: every native- entry is stale, and only those", () => {
  const caches = [
    c(1, `native-Linux-${LOCK}-47219700491-1`, "2026-12-03T22:52:59Z"),
    c(2, `native-Windows-${LOCK}-47100000000-1`, "2026-12-03T10:00:00Z"),
    c(3, `native-macOS-${LOCK}-47219700491-1`, "2026-12-03T22:59:42Z"),
    c(4, `rust-Linux-98d7-47219700491-1`, "2026-12-03T22:50:00Z"),
    c(5, `electron-Windows-${LOCK}-47219700491-1`, "2026-12-03T22:59:42Z"),
    c(6, `native-Windows-${LOCK}-47219700491-1`, "2026-12-03T22:52:59Z", "refs/pull/42/merge"),
  ];
  assert.deepEqual(stale(caches).map((x) => x.id).sort(), [1, 2, 3]);
});

// rust-cache keeps the cargo registry under `v0-rust-<job>-<os>-<arch>-<env hash>-<lock hash>`. A new toolchain or lock file
// makes a new entry and the old one stays until GitHub evicts something: main keeps the newest of each job's.
test("of each rust-cache registry family on main, all but the newest entry is stale", () => {
  const caches = [
    c(1, "v0-rust-lint-Linux-x64-0c0b627b-32521bff", "2026-12-01T17:49:29Z"),
    c(2, "v0-rust-lint-Linux-x64-148a8ee9-32521bff", "2026-12-01T23:11:19Z"),
    c(3, "v0-rust-windows-Windows_NT-x64-94688c0d-8fcd2700", "2026-12-01T22:04:04Z"),
    c(4, "v0-rust-windows-Windows_NT-x64-11111111-8fcd2700", "2026-12-01T20:00:00Z"),
    // Another job is another family, even when its name starts with this one's.
    c(5, "v0-rust-windows-tests-Windows_NT-x64-94688c0d-8fcd2700", "2026-12-01T21:00:00Z"),
    c(6, "v0-rust-linux-Linux-x64-148a8ee9-8fcd2700", "2026-12-01T18:43:09Z"),
  ];
  assert.deepEqual(stale(caches).map((x) => x.id).sort(), [1, 4]);
  assert.deepEqual(stale([...caches].reverse()).map((x) => x.id).sort(), [1, 4], "whatever order GitHub lists them in");
});

test("a registry key whose hashes are not two of 8 hex digits names no family: never stale", () => {
  const keep = [
    c(1, "v0-rust-lint-Linux-x64-0c0b627-32521bff", "2026-12-01T10:00:00Z"),
    c(2, "v0-rust-lint-Linux-x64-0c0b627-32521bff", "2026-12-01T11:00:00Z"),
    c(3, "v0-rust-lint-Linux-x64-0c0b627bb-32521bff", "2026-12-01T10:00:00Z"),
    c(4, "v0-rust-lint-Linux-x64-0c0b627bb-32521bff", "2026-12-01T11:00:00Z"),
    c(5, "v0-rust-lint-Linux-x64-0c0b627g-32521bff", "2026-12-01T10:00:00Z"),
    c(6, "v0-rust-lint-Linux-x64-0c0b627g-32521bff", "2026-12-01T11:00:00Z"),
  ];
  assert.deepEqual(stale(keep), []);
});
