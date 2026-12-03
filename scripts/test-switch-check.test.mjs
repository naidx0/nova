import { test } from "node:test";
import assert from "node:assert/strict";
import { mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { carriers, marker } from "./test-switch-check.mjs";

const SCRIPT = fileURLToPath(new URL("./test-switch-check.mjs", import.meta.url));

test("the marker is read from the test switch's own source", () => {
  assert.equal(marker('pub const MARKER: &str = "abc-store";\n'), "abc-store");
  assert.throws(() => marker("no marker here"), /no MARKER/);
  assert.match(marker(), /^[a-z-]{8,}$/);
});

test("a binary with the marker planted fails the check and a clean one passes", () => {
  const dir = mkdtempSync(join(tmpdir(), "test-switch-check-"));
  try {
    const planted = join(dir, "planted");
    const clean = join(dir, "clean");
    writeFileSync(planted, Buffer.concat([Buffer.from([0, 1, 2, 0xff]), Buffer.from(`${marker()}-1234-0-`), Buffer.from([0])]));
    writeFileSync(clean, Buffer.from([0, 1, 2, 0xff, 0x73, 0x65, 0x71]));
    assert.deepEqual(carriers([planted, clean]), [planted]);
    const run = (...files) => spawnSync(process.execPath, [SCRIPT, ...files], { encoding: "utf8", windowsHide: true });
    assert.equal(run(planted, clean).status, 1);
    assert.match(run(planted).stderr, /test switch/);
    assert.equal(run(clean).status, 0);
    assert.equal(run().status, 2, "no file named is a usage error, not a pass");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
