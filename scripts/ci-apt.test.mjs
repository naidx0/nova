// Run: node --test scripts/ci-apt.test.mjs
// scripts/ci-apt.sh, against fake sudo, timeout and apt-get. A download that fails or runs past its limit is tried once
// more, keeping what it fetched; a second failure fails the step with a sentence that names the call that stuck. The
// install itself reads only the downloaded files.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "ci-apt.sh");
const skip = process.platform === "win32" && "a CI script for Ubuntu runners";

/** `fail`: how many times each apt-get call fails, by its verb (update, download, install); 124 is timeout's "too slow". */
function run(fail = {}, args = ["libdbus-1-dev", "pkg-config"]) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ci-apt-"));
  const bin = path.join(dir, "bin");
  fs.mkdirSync(bin);
  const fake = (name, body) => fs.writeFileSync(path.join(bin, name), `#!/bin/sh\n${body}\n`, { mode: 0o755 });
  fake("sudo", 'exec "$@"');
  fake("rm", 'echo "rm $*" >> "$LOG"');
  // timeout <secs> cmd...: logs the limit; a call listed in $SLOW exits 124 as a real timeout does.
  fake("timeout", 'echo "timeout $1" >> "$LOG"; shift; "$@"; s=$?; [ "$s" = 77 ] && exit 124; exit $s');
  fake("apt-get", [
    'echo "apt-get $*" >> "$LOG"',
    'verb=update; case " $* " in *" --download-only "*) verb=download;; *" install "*) verb=install;; *" clean "*) verb=clean;; esac',
    'n=$(cat "$DIR/$verb" 2>/dev/null || echo 0); n=$((n + 1)); echo "$n" > "$DIR/$verb"',
    'eval "max=\\${FAIL_$verb:-0}"; eval "code=\\${CODE_$verb:-100}"',
    '[ "$n" -le "$max" ] && exit "$code"',
    "exit 0",
  ].join("\n"));
  const LOG = path.join(dir, "log");
  const env = { PATH: `${bin}:/usr/bin:/bin`, LOG, DIR: dir };
  for (const [verb, v] of Object.entries(fail)) { env[`FAIL_${verb}`] = String(v.times ?? v); if (v.slow) env[`CODE_${verb}`] = "77"; }
  const r = spawnSync("/bin/sh", [SCRIPT, ...args], { encoding: "utf8", env, windowsHide: true });
  const log = fs.existsSync(LOG) ? fs.readFileSync(LOG, "utf8").trim().split("\n") : [];
  fs.rmSync(dir, { recursive: true, force: true });
  return { status: r.status, log, stderr: r.stderr };
}
const OPTS = "-o Acquire::Retries=3 -o Acquire::http::Timeout=30";

test("one try: the man-page trigger off, the list, the download, then an install from what was downloaded, each under a limit", { skip }, () => {
  const r = run();
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(r.log, [
    "rm -f /var/lib/man-db/auto-update",
    "timeout 120", `apt-get update -q ${OPTS}`,
    "timeout 180", `apt-get install -y -q --no-install-recommends --download-only ${OPTS} libdbus-1-dev pkg-config`,
    "timeout 300", "apt-get install -y -q --no-install-recommends --no-download libdbus-1-dev pkg-config",
  ]);
});

test("a download past its limit is tried once more and keeps what it fetched; a second one fails the step and says what stuck", { skip }, () => {
  const again = run({ download: { times: 1, slow: true } });
  assert.equal(again.status, 0, again.stderr);
  assert.equal(again.log.filter((l) => l.includes("--download-only")).length, 2);
  assert.ok(!again.log.some((l) => /apt-get clean/.test(l)), "the packages already fetched stay for the second try");
  assert.match(again.stderr, /downloading the packages ran past 180 s \(try 1 of 2\)/);
  const down = run({ download: { times: 2, slow: true } });
  assert.equal(down.status, 1);
  assert.equal(down.log.filter((l) => l.includes("--download-only")).length, 2, "two tries, not more");
  assert.ok(!down.log.some((l) => l.includes("--no-download")), "no install after a failed download");
  assert.match(down.stderr, /apt: downloading the packages ran past 180 s twice: the package mirror is too slow or down; re-run the job/);
});

test("a failed list or install says which, and fails the step the second time", { skip }, () => {
  const list = run({ update: 2 });
  assert.equal(list.status, 1);
  assert.match(list.stderr, /apt: reading the package lists failed twice/);
  const inst = run({ install: 2 });
  assert.equal(inst.status, 1);
  assert.match(inst.stderr, /apt: installing the downloaded packages failed twice/);
  assert.equal(run({ install: 1 }).status, 0, "one failed install is tried again");
});

test("no package named is a usage error, not an empty install", { skip }, () => {
  const r = run({}, []);
  assert.equal(r.status, 2);
  assert.deepEqual(r.log, []);
});
