import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { pathToFileURL } from "node:url";
import { spawnSync } from "node:child_process";
import { gateRefs, makeBundle, readRemote, remotePlan, remoteScript, splitOutput, REPORT_MARK, REDS_MARK } from "./remote-gate.mjs";
import { remoteDecision, lastReds, wantCheck, claimRunner, waitForRunner, macIdle } from "./verify.mjs";

const cfg = { name: "pc", ssh: "u@h", shell: "wsl -e bash -l -s", dir: "~/gate-runner", fetch: "ssh://me@mac" };

test("readRemote takes a whole config and refuses one that lacks a field or does not parse", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "remote-"));
  const f = path.join(d, "remote.json");
  fs.writeFileSync(f, JSON.stringify(cfg));
  assert.deepEqual(readRemote(f), cfg);
  fs.writeFileSync(f, JSON.stringify({ ...cfg, fetch: "" }));
  assert.equal(readRemote(f), null);
  fs.writeFileSync(f, "{");
  assert.equal(readRemote(f), null);
  assert.equal(readRemote(path.join(d, "none.json")), null);
});

test("a gate with native changes splits: the native tests stay on the Mac, every other check goes to the runner at once", () => {
  assert.equal(remotePlan(["crates/core/src/a.rs", "native/scenes/src/x.rs"]), "split");
  assert.equal(remotePlan(["native\\kit\\src\\y.rs"]), "split");
  assert.equal(remotePlan(["crates/core/src/a.rs", "scripts/verify.mjs", "docs/x.md"]), "whole");
  // The runner is Linux (WSL): clippy runs there; the Mac leaves it to CI, so pin the platform of each side.
  const here = wantCheck("native", { platform: "darwin" }), there = wantCheck("no-native", { platform: "linux" });
  for (const c of ["fmt", "clippy", "guards", "rust tests", "script tests", "native tests"]) assert.notEqual(here(c), there(c), `${c} runs on exactly one machine`);
  assert.ok(here("native tests") && !there("native tests"));
  assert.match(remoteScript({ cfg, repo: "/r/.git", head: "a1", base: "b2", checks: "no-native" }), /gate="node scripts\/verify\.mjs touched --base b2 --checks no-native"/);
  assert.match(remoteScript({ cfg, repo: "/r/.git", head: "a1", base: "b2", noCache: true }), /gate="node scripts\/verify\.mjs touched --base b2 --no-cache"/, "a no-cache gate stays no-cache on the runner");
  assert.doesNotMatch(remoteScript({ cfg, repo: "/r/.git", head: "a1", base: "b2" }), /--no-cache/, "negative control: an ordinary remote gate keeps its result cache");
});

test("the runner fetches the head by a ref the Mac names, so a merge commit no branch points at still arrives", () => {
  const mac = fs.mkdtempSync(path.join(os.tmpdir(), "gate-mac-")), pc = fs.mkdtempSync(path.join(os.tmpdir(), "gate-pc-"));
  const git = (dir, ...a) => spawnSync("git", ["-C", dir, ...a], { encoding: "utf8", windowsHide: true });
  git(mac, "init", "-q"); git(mac, "config", "user.email", "t@t"); git(mac, "config", "user.name", "t");
  fs.writeFileSync(path.join(mac, "a"), "1"); git(mac, "add", "a"); git(mac, "commit", "-qm", "base");
  const base = git(mac, "rev-parse", "HEAD").stdout.trim();
  git(mac, "checkout", "-q", "--detach"); fs.writeFileSync(path.join(mac, "a"), "2"); git(mac, "commit", "-qam", "merge to gate");
  const head = git(mac, "rev-parse", "HEAD").stdout.trim();
  git(mac, "checkout", "-q", "-"); git(pc, "init", "-q");
  // The bug: by sha alone, the head is "not our ref". macOS's sshd drops GIT_PROTOCOL, so the runner speaks protocol v0 there.
  const bySha = git(pc, "-c", "protocol.version=0", "fetch", "-q", pathToFileURL(mac).href, head);
  assert.notEqual(bySha.status, 0); assert.match(bySha.stderr, /not our ref|unadvertised/);
  const refs = gateRefs(cfg);
  git(mac, "update-ref", refs.head, head); git(mac, "update-ref", refs.base, base);
  const s = remoteScript({ cfg, repo: "", head, base });
  const fetch = s.split("\n").find((l) => l.startsWith("git fetch")).replace(/'ssh:\/\/me@mac'/, `'${pathToFileURL(mac).href}'`).replace(" || exit 91", "");
  // The line's own words, run without a shell: on the PC `bash` on PATH is WSL's, which cannot see a Windows temp folder.
  const [cmd, ...args] = fetch.match(/'[^']*'|\S+/g).map((w) => w.replace(/^'(.*)'$/, "$1"));
  const r = spawnSync(cmd, args, { cwd: pc, encoding: "utf8", windowsHide: true, env: { ...process.env, GIT_CONFIG_COUNT: "1", GIT_CONFIG_KEY_0: "protocol.version", GIT_CONFIG_VALUE_0: "0" } });
  assert.equal(r.status, 0, `${fetch}\n${r.stderr}`);
  assert.equal(git(pc, "rev-parse", refs.head).stdout.trim(), head);
});
test("remoteScript fetches both commits from the Mac, runs the same touched gate and prints the report after the mark", () => {
  const s = remoteScript({ cfg, repo: "/Users/me/codeforge/.git", head: "a1", base: "b2" });
  assert.match(s, /cd "\$HOME"\/'gate-runner' \|\| exit 90/);
  assert.match(s, /git fetch -q --depth=300 'ssh:\/\/me@mac\/Users\/me\/codeforge\/.git' \+refs\/gate\/pc\/head:refs\/gate\/pc\/head \+refs\/gate\/pc\/base:refs\/gate\/pc\/base/);
  assert.match(s, /git checkout -q -f --detach a1/);
  assert.match(s, /gate="node scripts\/verify\.mjs touched --base b2"/);
  assert.ok(s.indexOf(`echo ${REPORT_MARK}`) > s.indexOf("verify.mjs touched"));
  // seqd is built for this head before the gate, so the tests that spawn it never find none or a stale one.
  const build = s.indexOf("cargo build -q -p sequence-daemon");
  assert.ok(build > s.indexOf("git checkout -q -f --detach a1") && build < s.indexOf("verify.mjs touched"), s);
  assert.match(s, /exit \$code$/, "the runner's exit is the gate's exit");
  assert.ok(s.indexOf("export VERIFY_NO_POOL=1") < s.indexOf("verify.mjs touched"), "the runner gates in its own warm checkout, not a pool one");
  assert.match(remoteScript({ cfg: { ...cfg, dir: "/srv/g it" }, repo: "/r", head: "a", base: "b" }), /cd '\/srv\/g it'/);
});

test("the runner keeps target dirs in its persistent cache and provisions pinned sccache there", () => {
  const s = remoteScript({ cfg, repo: "/r", head: "a1", base: "b2" });
  assert.match(s, /export VERIFY_TARGET_BASE="\$HOME\/\.cache\/sequence-verify-targets/);
  assert.ok(s.indexOf("export VERIFY_TARGET_BASE") < s.indexOf("cargo build -q -p sequence-daemon"), "the cache env is set before the runner builds or gates anything");
  assert.match(s, /sequence-sccache-bin/);
  assert.match(s, /sccache-v0\.19\.0-x86_64-unknown-linux-musl\.tar\.gz/);
  assert.match(s, /aa73c7270c997894038c0d8f0d297865f57569e1687883322bc431713d4bb9dd/);
  assert.match(s, /sha256sum -c/);
  assert.doesNotMatch(s, /cargo install sccache|latest/, "negative control: no unpinned package install or floating latest download");
});

test("the gate runs inside a D-Bus session with an unlocked keyring when the runner has one, and keeps its exit code", { skip: process.platform === "win32" && "the runner script is bash for a Linux runner; stubs need /bin/bash" }, () => {
  // Run the script's gate lines with stub commands on PATH: node prints whether a keyring session holds it and exits 7.
  const s = remoteScript({ cfg, repo: "/r", head: "a1", base: "b2" }).split("\n");
  const gate = s.slice(s.findIndex((l) => l.startsWith("gate=")), s.findIndex((l) => l.startsWith("code=")) + 1).join("\n");
  const run = (withKeyring) => {
    const bin = fs.mkdtempSync(path.join(os.tmpdir(), "rg-bin-"));
    const stub = (name, body) => { fs.writeFileSync(path.join(bin, name), `#!/bin/bash\n${body}\n`); fs.chmodSync(path.join(bin, name), 0o755); };
    stub("node", 'echo "node in keyring=${IN_KEYRING:-no} $*"; exit 7');
    if (withKeyring) {
      stub("dbus-run-session", 'shift; IN_KEYRING=yes exec "$@"');
      stub("gnome-keyring-daemon", 'cat > /dev/null; echo "unlocked $*" >&2');
    }
    const script = `export PATH="${bin}:/usr/bin:/bin"\nout=$(mktemp)\n${gate}\necho "code=$code"\ncat "$out" >&2`;
    const r = spawnSync("/bin/bash", ["-c", script], { env: { PATH: `${bin}:/usr/bin:/bin` }, encoding: "utf8", windowsHide: true });
    fs.rmSync(bin, { recursive: true, force: true });
    return r.stdout + r.stderr;
  };
  const kept = run(true);
  assert.match(kept, /node in keyring=yes scripts\/verify\.mjs touched --base b2/);
  assert.match(kept, /unlocked --unlock --components=secrets/);
  assert.match(kept, /code=7/, "the gate's exit, not tee's or the session's");
  // Control: a runner without the keyring tools runs the gate bare, and still reports its exit.
  const bare = run(false);
  assert.match(bare, /node in keyring=no scripts\/verify\.mjs touched --base b2/);
  assert.match(bare, /code=7/);
});

test("splitOutput separates the live log, the report and the red test lines", () => {
  const out = `step 1\nstep 2\n${REPORT_MARK}\n# Verify report: touched, FAIL\nx\n${REDS_MARK}\n        FAIL [   1.0s] (3/9) seq-shell tests::doc\n`;
  assert.deepEqual(splitOutput(out), { log: "step 1\nstep 2\n", report: "# Verify report: touched, FAIL\nx\n", reds: "        FAIL [   1.0s] (3/9) seq-shell tests::doc\n" });
  assert.deepEqual(splitOutput(`a\n${REPORT_MARK}\n# r\n`), { log: "a\n", report: "# r\n", reds: "" }, "an older runner sends no reds");
  assert.deepEqual(splitOutput("died early\n"), { log: "died early\n", report: "", reds: "" });
});

test("remoteScript sends the red cargo test lines of the run's step logs after the report", () => {
  const s = remoteScript({ cfg, repo: "/r", head: "a", base: "b" });
  assert.ok(s.indexOf(`echo ${REDS_MARK}`) > s.indexOf(`echo ${REPORT_MARK}`));
  assert.match(s, /grep -hE '\^\[\[:space:\]\]\*FAIL \\\[' "\$\{report%\.md\}"\/logs\/\*cargo-test\*\.log/);
});

test("red lines saved where the remote report sits are what lastReds re-runs first", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "reds-"));
  const report = path.join(d, "2026-11-21T20-00-00-pc.md");
  fs.writeFileSync(report, "# Verify report: touched, FAIL\n");
  fs.mkdirSync(path.join(d, "2026-11-21T20-00-00-pc", "logs"), { recursive: true });
  fs.writeFileSync(path.join(d, "2026-11-21T20-00-00-pc", "logs", "05-cargo-test-on-pc.log"), splitOutput(`${REPORT_MARK}\n# r\n${REDS_MARK}\n        FAIL [   1.0s] (3/9) sequence-core::rev1174 check_reads\n`).reds);
  const got = lastReds([{ branch: "feat/x", verdict: "fail", report, mode: "touched", runner: "pc" }], "feat/x");
  assert.deepEqual(got.crates, [{ pkg: "sequence-core", bin: "rev1174", test: "check_reads" }]);
});

test("remoteDecision: the PC first, even with the Mac free; each reason to gate here", () => {
  const ok = { cfg, clean: true, refusal: null, outHeld: false, up: () => true };
  assert.equal(remoteDecision(ok), "go", "an eligible gate goes to the PC");
  assert.match(remoteDecision({ ...ok, cfg: null }), /no second runner/);
  assert.match(remoteDecision({ ...ok, clean: false }), /uncommitted/);
  assert.match(remoteDecision({ ...ok, refusal: "1 native path(s) changed" }), /native/);
  assert.match(remoteDecision({ ...ok, outHeld: true }), /already on pc/);
  assert.match(remoteDecision({ ...ok, up: () => false }), /does not answer/);
  let asked = 0;
  remoteDecision({ ...ok, refusal: "native", up: () => { asked++; return true; } });
  assert.equal(asked, 0, "a gate that must stay here never waits on ssh");
});

test("claimRunner: one live gate holds the PC; a dead holder or a stale ownerless folder is taken over, a fresh one is not", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "remote-claim-")), out = path.join(d, "remote-pc");
  const alive = (pid) => pid === 11 || pid === 22;
  assert.equal(claimRunner(out, "remote:a", { pid: 11, alive }), true, "a free runner is taken");
  assert.equal(fs.readFileSync(path.join(out, "owner"), "utf8"), "remote:a 11");
  assert.equal(claimRunner(out, "remote:b", { pid: 22, alive }), false, "a second gate cannot take a held runner");
  assert.equal(claimRunner(out, "remote:b", { pid: 22, alive: (pid) => pid === 22 }), true, "a dead holder's folder is reclaimed");
  assert.equal(fs.readFileSync(path.join(out, "owner"), "utf8"), "remote:b 22");
  fs.rmSync(out, { recursive: true }); fs.mkdirSync(out);
  assert.equal(claimRunner(out, "remote:c", { pid: 33, alive }), false, "a folder being taken (no owner yet) is held");
  assert.equal(claimRunner(out, "remote:c", { pid: 33, alive, now: Date.now() + 2 * 60_000 }), true, "an ownerless folder over a minute old is stale");
});

test("waitForRunner: a busy PC is waited for; an idle Mac or the time limit ends the wait", async () => {
  let n = 0, waits = 0;
  const wait = async () => { waits++; };
  assert.equal(await waitForRunner({ claim: () => ++n >= 3, wait }), true, "taken on the third poll");
  assert.equal(waits, 2);
  waits = 0;
  assert.equal(await waitForRunner({ claim: () => false, giveUp: () => true, wait }), false, "an idle Mac slot gates here at once");
  assert.equal(waits, 0);
  let t = 0;
  assert.equal(await waitForRunner({ claim: () => false, wait: async () => { t += 60_000; }, now: () => t, limitMs: 5 * 60_000 }), false, "a runner busy past the limit gates here");
  assert.equal(t, 5 * 60_000);
});

test("macIdle: a free heavy slot with nobody queued for one", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "remote-idle-"));
  assert.equal(macIdle(d, 2), true, "no slot held, no queue");
  fs.mkdirSync(path.join(d, "slot1"));
  assert.equal(macIdle(d, 2), true, "one of two slots free");
  fs.mkdirSync(path.join(d, "light1"));
  assert.equal(macIdle(d, 2), true, "a light job does not hold a heavy slot");
  fs.mkdirSync(path.join(d, "slot2"));
  assert.equal(macIdle(d, 2), false, "both heavy slots held");
  fs.rmSync(path.join(d, "slot2"), { recursive: true });
  fs.mkdirSync(path.join(d, "queue")); fs.writeFileSync(path.join(d, "queue", "00123-9"), "x");
  assert.equal(macIdle(d, 2), false, "a gate already waits for a slot");
});

test("claimRunner: two gates racing to take over a stale holder folder end with one holder", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "remote-race-")), out = path.join(d, "remote-pc");
  fs.mkdirSync(out); fs.writeFileSync(path.join(out, "owner"), "remote:dead 7");
  const alive = (pid) => pid === 11 || pid === 22;
  let second = null;
  // Gate 11 judged the folder stale; before it takes it over, gate 22 runs its whole claim on the same stale folder.
  const first = claimRunner(out, "remote:a", { pid: 11, alive, between: () => { second = claimRunner(out, "remote:b", { pid: 22, alive }); } });
  assert.equal(second, true, "the gate that took the stale folder first holds the runner");
  assert.equal(first, false, "the slower gate must not also think it holds the runner");
  assert.equal(fs.readFileSync(path.join(out, "owner"), "utf8"), "remote:b 22", "the winner's claim survives");
  assert.deepEqual(fs.readdirSync(d), ["remote-pc"], "no moved-aside folder is left behind");
});

// The PC gates on the Mac (Nov 25 2026): the commits travel inside the script as a bundle, and the Mac runs the whole gate.
const mac = { name: "mac", ssh: "u@mac", sshBin: "C:/Program Files/Git/usr/bin/ssh.exe", shell: "bash -l -s", dir: "~/dev/wt-gate-runner", send: "bundle", native: true };

test("a runner the commits are sent to needs no fetch URL; one with neither is refused", () => {
  const d = fs.mkdtempSync(path.join(os.tmpdir(), "remote-"));
  const f = path.join(d, "remote.json");
  fs.writeFileSync(f, JSON.stringify(mac));
  assert.deepEqual(readRemote(f), mac);
  const { send, ...neither } = mac;
  fs.writeFileSync(f, JSON.stringify(neither));
  assert.equal(readRemote(f), null);
  fs.writeFileSync(f, JSON.stringify({ ...mac, send: "push" }));
  assert.equal(readRemote(f), null, "only a bundle is a way to send");
});

test("a Mac runner takes the whole gate, native tests too; a Linux one still splits", () => {
  const files = ["crates/core/src/a.rs", "native/scenes/src/x.rs"];
  assert.equal(remotePlan(files, mac), "whole");
  assert.equal(remotePlan(files, cfg), "split");
  assert.equal(remotePlan(files), "split");
});

test("a runner never sends the gate on: VERIFY_NO_REMOTE is set before the gate runs, for either kind of runner", () => {
  for (const c of [cfg, mac]) {
    const s = remoteScript({ cfg: c, repo: "/r/.git", head: "a1", base: "b2", bundle: c === mac ? "QUJD" : "" });
    assert.ok(s.indexOf("export VERIFY_NO_REMOTE=1") > -1 && s.indexOf("export VERIFY_NO_REMOTE=1") < s.indexOf("verify.mjs touched"), s);
  }
  const s = remoteScript({ cfg: mac, repo: "/r/.git", head: "a1", base: "b2", bundle: "" });
  assert.doesNotMatch(s, /git fetch .*ssh:/, "a bundle runner reaches back to nobody");
  assert.match(s, /git cat-file -e a1\^\{commit\} && git cat-file -e b2\^\{commit\} \|\| exit 91/, "with no bundle it checks it has both");
});

test("the bundle carries exactly the commits the runner lacks, and the runner's script lands both gate refs from it", { skip: process.platform === "win32" && "the runner script is bash; stubs need /bin/bash" }, () => {
  const git = (dir, ...a) => spawnSync("git", ["-C", dir, ...a], { encoding: "utf8", windowsHide: true });
  const pc = fs.mkdtempSync(path.join(os.tmpdir(), "gate-pc-")), runner = fs.mkdtempSync(path.join(os.tmpdir(), "gate-mac-"));
  git(pc, "init", "-q"); git(pc, "config", "user.email", "t@t"); git(pc, "config", "user.name", "t");
  fs.writeFileSync(path.join(pc, "a"), "1"); git(pc, "add", "a"); git(pc, "commit", "-qm", "main");
  const main = git(pc, "rev-parse", "HEAD").stdout.trim();
  assert.equal(git(runner, "clone", "-q", pc, ".").status, 0);
  git(pc, "update-ref", "refs/remotes/origin/main", main);
  fs.writeFileSync(path.join(pc, "a"), "2"); git(pc, "commit", "-qam", "base"); const base = git(pc, "rev-parse", "HEAD").stdout.trim();
  git(pc, "checkout", "-q", "--detach"); fs.writeFileSync(path.join(pc, "a"), "3"); git(pc, "commit", "-qam", "merge to gate");
  const head = git(pc, "rev-parse", "HEAD").stdout.trim();
  const refs = gateRefs(mac);
  git(pc, "update-ref", refs.head, head); git(pc, "update-ref", refs.base, base);
  // Negative control: the runner lacks both commits before the bundle.
  assert.notEqual(git(runner, "cat-file", "-e", `${head}^{commit}`).status, 0);
  const bundle = makeBundle({ root: pc, refs, exclude: main });
  assert.ok(bundle.length > 0);
  // A bundle file, not /dev/stdin: git reads a bundle by seeking, which a pipe refuses on Linux.
  const heads = (b64) => { const f = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "gate-b-")), "b.bundle"); fs.writeFileSync(f, Buffer.from(b64, "base64")); return spawnSync("git", ["bundle", "list-heads", f], { cwd: runner, encoding: "utf8", windowsHide: true }).stdout; };
  const listed = heads(bundle);
  assert.match(listed, new RegExp(head)); assert.match(listed, new RegExp(base));
  const s = remoteScript({ cfg: { ...mac, dir: runner }, repo: "", head, base, bundle }).split("\n");
  const land = s.slice(1, s.findIndex((l) => l.startsWith("git checkout"))).join("\n");
  const r = spawnSync("bash", ["-c", land], { encoding: "utf8", windowsHide: true });
  assert.equal(r.status, 0, `${land.slice(0, 400)}\n${r.stderr}`);
  assert.equal(git(runner, "rev-parse", refs.head).stdout.trim(), head);
  assert.equal(git(runner, "rev-parse", refs.base).stdout.trim(), base);
  // The runner already has the base (it is on its origin/main): the bundle leaves that ref out, and the script still lands both.
  // A clone now takes the base from the branch it is on (the head is on no branch, so it stays out).
  const runner2 = fs.mkdtempSync(path.join(os.tmpdir(), "gate-mac-"));
  assert.equal(git(runner2, "clone", "-q", pc, ".").status, 0);
  assert.equal(git(runner2, "cat-file", "-e", `${base}^{commit}`).status, 0);
  const onlyHead = makeBundle({ root: pc, refs, exclude: base });
  assert.doesNotMatch(heads(onlyHead), /refs\/gate\/mac\/base/);
  const s2 = remoteScript({ cfg: { ...mac, dir: runner2 }, repo: "", head, base, bundle: onlyHead }).split("\n");
  const r2 = spawnSync("bash", ["-c", s2.slice(1, s2.findIndex((l) => l.startsWith("git checkout"))).join("\n")], { encoding: "utf8", windowsHide: true });
  assert.equal(r2.status, 0, r2.stderr);
  assert.equal(git(runner2, "rev-parse", refs.head).stdout.trim(), head);
  // Everything already there: no bundle is made, and the script's own check still passes.
  assert.equal(makeBundle({ root: pc, refs, exclude: head }), "");
  const again = remoteScript({ cfg: { ...mac, dir: runner }, repo: "", head, base, bundle: "" }).split("\n");
  assert.equal(spawnSync("bash", ["-c", again.slice(1, again.findIndex((l) => l.startsWith("git checkout"))).join("\n")], { windowsHide: true }).status, 0);
});

test("remoteScript with a command runs that command in the runner's warm checkout instead of the gate, and sends no report", () => {
  const cfg = { name: "pc", dir: "~/gate-runner", fetch: "ssh://m@h" };
  const s = remoteScript({ cfg, repo: "/r/.git", head: "a1", base: "a1", cmd: ["cargo", "nextest", "run", "-p", "seq-shell", "--no-fail-fast", "-E", "test(a) | test(b)"] });
  assert.match(s, /git checkout -q -f --detach a1/);
  const gate = s.split("\n").find((l) => l.startsWith("gate="));
  const r = spawnSync("bash", ["-c", `${gate}; printf '%s\\n' "$gate"; eval "set -- $gate"; printf '<%s>' "$@"`], { encoding: "utf8", windowsHide: true });
  assert.equal(r.stdout.trim().split("\n").pop(), "<cargo><nextest><run><-p><seq-shell><--no-fail-fast><-E><test(a) | test(b)>", "the filter's spaces and bars survive the shell");
  assert.doesNotMatch(s, /verify\.mjs touched/, "negative control: no gate runs");
  assert.doesNotMatch(s, new RegExp(REPORT_MARK), "a test run has no report to send back");
  assert.match(s, /exit \$code$/);
});

test("testOnRunner: a clean tree goes to the PC at any Mac load, native packages too", async () => {
  const { testOnRunner } = await import("./verify.mjs");
  const cfg = { name: "pc" }, base = { cfg, clean: true, env: {} };
  assert.equal(testOnRunner(base), "go");
  assert.match(testOnRunner({ ...base, clean: false }), /uncommitted/);
  assert.match(testOnRunner({ ...base, cfg: null }), /no second runner/);
  assert.match(testOnRunner({ ...base, env: { VERIFY_NO_REMOTE: "1" } }), /VERIFY_NO_REMOTE/);
});

test("slotTestCommand: a cargo test can run on the PC; build, scripts and local paths cannot", async () => {
  const { slotTestCommand } = await import("./verify.mjs");
  assert.deepEqual(slotTestCommand(["cargo", "nextest", "run", "-p", "seq-guards", "--no-fail-fast"]), { cmd: "cargo", args: ["nextest", "run", "-p", "seq-guards", "--no-fail-fast"] });
  assert.ok(slotTestCommand(["cargo", "test", "-p", "seq-shell", "--", "--exact", "a::b"]));
  assert.ok(slotTestCommand(["cargo", "nextest", "run", "--manifest-path", "native/Cargo.toml", "-p", "nova-kit"]), "a native package runs on the PC too");
  assert.equal(slotTestCommand(["cargo", "build", "--release", "-p", "sequence-daemon"]), null);
  assert.equal(slotTestCommand(["sh", "ab.sh"]), null);
  assert.equal(slotTestCommand(["cargo", "nextest", "run", "-p", "seq-shell", "--target-dir", "/tmp/x"]), null);
  assert.equal(slotTestCommand(["cargo", "test", "-p", "core", "/Users/devuser/x"]), null);
});

test("a PC worker runs in a checkout of its own, made on first use, with its own refs and a share of the cores", async () => {
  const { remoteScript, workerCfg, gateRefs } = await import("./remote-gate.mjs");
  const cfg = workerCfg({ name: "pc", ssh: "x", shell: "bash", dir: "~/gate-runner", fetch: "ssh://m@h" }, 3, 4);
  assert.equal(cfg.name, "pc-w3"); assert.equal(cfg.dir, "~/gate-runner-w3");
  assert.deepEqual(gateRefs(cfg), { head: "refs/gate/pc-w3/head", base: "refs/gate/pc-w3/base" });
  const s = remoteScript({ cfg, repo: "/r/.git", head: "a1", base: "a1", cmd: ["cargo", "nextest", "run", "-p", "seq-guards"] });
  assert.match(s, /\[ -d "\$HOME"\/'gate-runner-w3' \] \|\| git -C "\$HOME"\/'gate-runner' worktree add -q --detach "\$HOME"\/'gate-runner-w3'/);
  assert.match(s, /export CARGO_BUILD_JOBS='4' NEXTEST_TEST_THREADS='4'/);
  assert.match(s, /cd "\$HOME"\/'gate-runner-w3' \|\| exit 90/);
  const plain = remoteScript({ cfg: { name: "pc", ssh: "x", shell: "bash", dir: "~/gate-runner", fetch: "ssh://m@h" }, repo: "/r/.git", head: "a1", base: "a1", cmd: ["cargo", "test"] });
  assert.doesNotMatch(plain, /worktree add/, "negative control: the gate's own checkout is not a worker");
});
