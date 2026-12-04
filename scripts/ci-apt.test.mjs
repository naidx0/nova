// Run: node --test scripts/ci-apt.test.mjs
// scripts/ci-apt.sh against fake sudo and apt-get, under the real `timeout` with its seconds scaled down. The lists and
// the download are tried twice (a mirror can trickle), each try stopped at its limit and killed after a short grace even
// when apt ignores TERM; the install reads only the downloaded files and runs once, since a stopped dpkg refuses a second
// go. Each phase's last sentence says what it does and what each try did.
import test from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "ci-apt.sh");
const which = (n) => spawnSync("/bin/sh", ["-c", `command -v ${n}`], { encoding: "utf8", windowsHide: true }).stdout.trim();
// The runner's `timeout` is uutils' (Ubuntu 26.04), which kills only its own child; GNU's kills the child's whole group.
// CI_APT_TIMEOUT runs these with another one (a Mac: `uu-timeout` from uutils-coreutils, `timeout` from coreutils).
const REAL_TIMEOUT = process.platform === "win32" ? "" : process.env.CI_APT_TIMEOUT || which("timeout") || which("gtimeout");
const REAL_SETSID = process.platform === "win32" ? "" : which("setsid");
const skip = process.platform === "win32" ? "a CI script for Ubuntu runners" : !REAL_TIMEOUT && "needs a timeout command (coreutils)";

/** `act`: per apt verb (update, download, install), what each try does in order: "ok", "fail" (exit 100), "slow" (runs
 *  past the limit), "stubborn" (runs past it and ignores TERM). Tries beyond the list are "ok". */
function run(act = {}, args = ["libdbus-1-dev", "pkg-config"]) {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "ci-apt-"));
  const bin = path.join(dir, "bin");
  fs.mkdirSync(bin);
  const fake = (name, body) => fs.writeFileSync(path.join(bin, name), `#!/bin/sh\n${body}\n`, { mode: 0o755 });
  fake("sudo", 'echo "sudo $1" >> "$LOG"; exec "$@"');
  fake("rm", 'case "$*" in *man-db*) echo "rm $*" >> "$LOG";; *) exec /bin/rm "$@";; esac');
  // util-linux's setsid on Linux; a Mac has none, so the same system call through perl.
  if (!REAL_SETSID) fake("setsid", 'exec perl -MPOSIX -e \'POSIX::setsid(); exec @ARGV or die "setsid: $!"\' -- "$@"');
  // timeout [-k <grace>] <limit> cmd...: logged as given, then the real one with 1 s for the limit (and the grace, if any).
  fake("timeout", [
    'if [ "$1" = -k ]; then echo "timeout $1 $2 $3" >> "$LOG"; shift 3; kill="-k 1"; else echo "timeout $1" >> "$LOG"; shift; kill=; fi',
    `exec "${REAL_TIMEOUT}" $kill 1 "$@"`,
  ].join("\n"));
  fake("apt-get", [
    'echo "apt-get $*" >> "$LOG"',
    'verb=update; case " $* " in *" --download-only "*) verb=download;; *" install "*) verb=install;; esac',
    'n=$(cat "$DIR/$verb" 2>/dev/null || echo 0); n=$((n + 1)); echo "$n" > "$DIR/$verb"',
    'eval "plan=\\${ACT_$verb:-}"; what=$(echo "$plan" | tr , "\\n" | sed -n "${n}p")',
    '[ "$verb" = install ] && [ -e "$DIR/dpkg-interrupted" ] && { echo "E: dpkg was interrupted" >&2; exit 100; }',
    'case "$what" in',
    '  fail) exit 100;;',
    '  slow) [ "$verb" = install ] && touch "$DIR/dpkg-interrupted"; sleep 30;;',
    "  stubborn) trap '' TERM; sleep 30;;",
    "esac",
    "exit 0",
  ].join("\n"));
  const LOG = path.join(dir, "log");
  const env = { PATH: `${bin}:/usr/bin:/bin`, LOG, DIR: dir };
  for (const [verb, tries] of Object.entries(act)) env[`ACT_${verb}`] = tries.join(",");
  const t0 = Date.now();
  const r = spawnSync("/bin/sh", [SCRIPT, ...args], { encoding: "utf8", env, windowsHide: true, timeout: 60000 });
  const log = fs.existsSync(LOG) ? fs.readFileSync(LOG, "utf8").trim().split("\n") : [];
  fs.rmSync(dir, { recursive: true, force: true });
  return { status: r.status, log, stderr: r.stderr, ms: Date.now() - t0 };
}
const NET = "-o Acquire::Retries=3 -o Acquire::http::Timeout=30";
const count = (r, re) => r.log.filter((l) => re.test(l)).length;

test("one try each: as root, every apt call under a limit with a kill after the grace, the install from the downloaded files only", { skip }, () => {
  const r = run();
  assert.equal(r.status, 0, r.stderr);
  assert.deepEqual(r.log, [
    "sudo rm", "rm -f /var/lib/man-db/auto-update",
    "sudo timeout", "timeout -k 10 60", `apt-get update -q ${NET}`,
    "sudo timeout", "timeout -k 10 180", `apt-get install -y -q --no-install-recommends --download-only ${NET} libdbus-1-dev pkg-config`,
    "sudo timeout", "timeout -k 10 150", "apt-get install -y -q --no-install-recommends --no-download -o DPkg::Lock::Timeout=60 libdbus-1-dev pkg-config",
  ]);
});

test("a download that ignores TERM is killed after the grace and the second try runs, keeping what the first fetched", { skip }, () => {
  const r = run({ download: ["stubborn"] });
  assert.equal(r.status, 0, r.stderr);
  assert.equal(count(r, /--download-only/), 2);
  assert.ok(r.ms < 15000, `killed within the grace, not left to the step's limit (${r.ms} ms)`);
  assert.match(r.stderr, /apt: downloading the packages: try 1 ran past 180 s/);
  assert.ok(!r.log.some((l) => /apt-get clean/.test(l)), "the packages already fetched stay for the second try");
});

test("two failed downloads fail the step with one sentence that says what each try did and blames the mirror", { skip }, () => {
  const slow = run({ download: ["slow", "slow"] });
  assert.equal(slow.status, 1);
  assert.equal(count(slow, /--no-download/), 0, "no install after a failed download");
  assert.match(slow.stderr, /apt: downloading the packages did not finish: try 1 ran past 180 s, try 2 ran past 180 s; the package mirror is slow or down: re-run the job\n$/);
  const mixed = run({ update: ["fail", "slow"] });
  assert.equal(mixed.status, 1);
  assert.match(mixed.stderr, /apt: reading the package lists did not finish: try 1 failed \(exit 100\), try 2 ran past 60 s; the package mirror is slow or down: re-run the job\n$/);
});

test("the install runs once: a stopped install is not tried over an interrupted dpkg, and its sentence does not blame the mirror", { skip }, () => {
  const r = run({ install: ["slow"] });
  assert.equal(r.status, 1);
  assert.equal(count(r, /--no-download/), 1);
  assert.match(r.stderr, /apt: installing the downloaded packages did not finish: it ran past 150 s; it reads no network, so the lines above say why\n$/);
  assert.doesNotMatch(r.stderr, /mirror/);
  const failed = run({ install: ["fail"] });
  assert.match(failed.stderr, /apt: installing the downloaded packages did not finish: it failed \(exit 100\); it reads no network, so the lines above say why\n$/);
});

test("no package named is a usage error, not an empty install", { skip }, () => {
  const r = run({}, []);
  assert.equal(r.status, 2);
  assert.deepEqual(r.log, []);
});
