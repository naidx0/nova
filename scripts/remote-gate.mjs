// A second gate runner: the touched gate of a commit, run on another machine over ssh (docs/WORKFLOW.md "Second runner").
// The machine is named in ~/dev/.heavy/remote.json (machine-local, never in the repo):
//   { "name": "desktop-pc00001", "ssh": "pcuser@192.0.2.10", "shell": "wsl -e bash -l -s",
//     "dir": "~/gate-runner", "fetch": "ssh://devuser@192.0.2.20" }
// `shell` is the remote command that reads the script on stdin. On a Windows PC that is WSL Linux, not Windows: Linux takes the same
// unix code paths as macOS (cfg(unix)), where native Windows takes others and goes red on lints macOS never sees.
// It fetches the head and base commits from this Mac, runs the same `verify.mjs touched --base`, and sends its report back. The
// report is kept here word for word, and a PASS is recorded as tree-green, so the push that follows reuses it. Native changes never go
// there: the native suite proves the macOS app, and running it on Windows would check less.
// The other way round (Nov 25 2026, the PC's lanes gate on the Mac): a Windows PC names the Mac with
//   { "name": "mac", "ssh": "devuser@192.0.2.20", "sshBin": "C:/Program Files/Git/usr/bin/ssh.exe", "shell": "bash -l -s",
//     "dir": "~/dev/wt-gate-runner", "send": "bundle", "native": true }
// `send: "bundle"` ships the commits inside the script as a git bundle, because a Mac over ssh can neither reach the PC's repository
// (Windows' ssh shell mangles its path) nor GitHub (its Keychain is locked outside the desktop session). `native` says the runner is a
// Mac, so the whole gate, native tests included, goes there. `sshBin`: Windows' own ssh.exe hangs on a piped stdin; Git's does not.
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { spawn, spawnSync } from "node:child_process";

export const REPORT_MARK = "@@verify-remote-report@@";
export const REDS_MARK = "@@verify-remote-reds@@";

/** The second runner's config, or null when there is none or it lacks a field. */
export function readRemote(file = path.join(process.env.VERIFY_HEAVY_HOME ?? path.join(os.homedir(), "dev", ".heavy"), "remote.json")) {
  try {
    const c = JSON.parse(fs.readFileSync(file, "utf8"));
    const has = (k) => typeof c[k] === "string" && c[k];
    return ["name", "ssh", "shell", "dir"].every(has) && (has("fetch") || c.send === "bundle") ? c : null;
  } catch { return null; }
}

/** How a touched gate of these changed files splits across the two machines (Nov 23 2026: 2 to 7 minutes per check): "whole" goes to
 *  the runner; "split" sends every check but the native tests there while the Mac, the only machine that proves the macOS app, runs the
 *  native tests at the same time. */
export function remotePlan(files, cfg = null) {
  if (cfg?.native) return "whole";
  return files.some((f) => f.replaceAll("\\", "/").startsWith("native/")) ? "split" : "whole";
}

/** The refs the Mac's repository holds for the runner to fetch: a head with no ref (a merge commit made to gate a PR) is not something
 *  a plain fetch by sha can ask for ("not our ref"); a named ref always is. */
export const gateRefs = (cfg) => ({ head: `refs/gate/${cfg.name}/head`, base: `refs/gate/${cfg.name}/base` });

/** Worker k of a runner: its own checkout (a worktree of the runner's, made on first use), its own gate refs and a share of the
 *  runner's cores, so several lane test runs go there at once. */
export const workerCfg = (cfg, k, workers = 4) => ({ ...cfg, name: `${cfg.name}-w${k}`, dir: `${cfg.dir}-w${k}`, worktreeOf: cfg.dir, jobs: String(Math.max(1, Math.floor(16 / workers))) });

const q = (s) => `'${String(s).replaceAll("'", "'\\''")}'`;

/** The ssh program for this runner: Git for Windows' ssh where the config names it (Windows' own hangs on a piped stdin). */
export const sshBin = (cfg) => cfg?.sshBin || "ssh";

/** The commits the runner lacks, as a base64 git bundle of the two gate refs: everything not already in `exclude` (the runner's own
 *  origin/main when this repository has it, else this repository's). "" when the runner has them all already. */
export function makeBundle({ root, refs, exclude, run = spawnSync }) {
  const file = path.join(fs.mkdtempSync(path.join(os.tmpdir(), "gate-bundle-")), "gate.bundle");
  try {
    const r = run("git", ["-C", root, "bundle", "create", "-q", file, refs.head, refs.base, "--not", exclude], { encoding: "utf8", windowsHide: true });
    return r.status === 0 && fs.existsSync(file) ? fs.readFileSync(file).toString("base64") : "";
  } finally { fs.rmSync(path.dirname(file), { recursive: true, force: true }); }
}

/** The bash script the second runner runs: fetch both commits from this Mac, check out the head, run the gate, print the report. */
export function remoteScript({ cfg, repo, head, base, checks = "all", bundle = "", noCache = false, cmd = null }) {
  const dir = cfg.dir.startsWith("~/") ? `"$HOME"/${q(cfg.dir.slice(2))}` : q(cfg.dir);
  const refs = gateRefs(cfg);
  const home = (d) => (d.startsWith("~/") ? `"$HOME"/${q(d.slice(2))}` : q(d));
  return [
    "set -u",
    ...(cfg.worktreeOf ? [`[ -d ${dir} ] || git -C ${home(cfg.worktreeOf)} worktree add -q --detach ${dir} >/dev/null 2>&1 || exit 90`,
      `export CARGO_BUILD_JOBS=${q(cfg.jobs)} NEXTEST_TEST_THREADS=${q(cfg.jobs)}`] : []),
    `cd ${dir} || exit 90`,
    ...(cfg.send === "bundle"
      ? [
          // The commits arrive inside this script. A ref whose commit the runner has already (the base, on its origin/main) is left
          // out of the bundle, so the fetch takes whichever gate refs it holds and the check below proves both commits are here.
          ...(bundle ? ["b=$(mktemp)", `base64 --decode > "$b" <<'@@gate-bundle@@' || exit 91`, bundle.replace(/(.{76})/g, "$1\n").trimEnd(), "@@gate-bundle@@",
            `git fetch -q "$b" "+refs/gate/${cfg.name}/*:refs/gate/${cfg.name}/*" || exit 91`, 'rm -f "$b"'] : []),
          `git cat-file -e ${head}^{commit} && git cat-file -e ${base}^{commit} || exit 91`,
        ]
      : [`git fetch -q --depth=300 ${q(cfg.fetch + repo)} +${refs.head}:${refs.head} +${refs.base}:${refs.base} || exit 91`]),
    `git checkout -q -f --detach ${head} || exit 92`,
    "git clean -fdq -e .venv-dev -e node_modules -e target || exit 93",
    "[ -d .venv-dev ] || sh scripts/setup-dev.sh > /dev/null 2>&1",
    // WSL's /tmp did not keep the target dir across the runner's restarts; its cache does. VERIFY_TARGET_BASE is read by warmTarget.
    "export VERIFY_TARGET_BASE=\"$HOME/.cache/sequence-verify-targets\"",
    // One pinned Linux sccache in the runner's cache. A checksum failure or a network failure leaves rustc uncached, as before.
    "sccache_bin=\"$HOME/.cache/sequence-sccache-bin/sccache\"",
    "if ! command -v sccache >/dev/null 2>&1 && [ ! -x \"$sccache_bin\" ]; then",
    "  sccache_tmp=$(mktemp -d)",
    "  mkdir -p \"$HOME/.cache/sequence-sccache-bin\"",
    "  if curl -fsSL -o \"$sccache_tmp/sccache.tar.gz\" https://github.com/mozilla/sccache/releases/download/v0.19.0/sccache-v0.19.0-x86_64-unknown-linux-musl.tar.gz && printf '%s  %s\\n' aa73c7270c997894038c0d8f0d297865f57569e1687883322bc431713d4bb9dd \"$sccache_tmp/sccache.tar.gz\" | sha256sum -c - && tar -xzf \"$sccache_tmp/sccache.tar.gz\" -C \"$sccache_tmp\"; then",
    "    mv \"$sccache_tmp/sccache-v0.19.0-x86_64-unknown-linux-musl/sccache\" \"$sccache_bin.tmp\" && chmod +x \"$sccache_bin.tmp\" && mv \"$sccache_bin.tmp\" \"$sccache_bin\"",
    "  else",
    "    echo 'runner: pinned sccache download failed; rustc runs without the shared compile cache'",
    "  fi",
    "  rm -rf \"$sccache_tmp\"",
    "fi",
    "if ! command -v sccache >/dev/null 2>&1 && [ -x \"$sccache_bin\" ]; then export PATH=\"$HOME/.cache/sequence-sccache-bin:$PATH\"; fi",
    // The tests that spawn seqd (plugin_turn, bench-agents) use the built one; this checkout gates many heads, so it is
    // built for this one (incremental: its crates are the ones the tests compile). A failed build leaves those tests red.
    "cargo build -q -p sequence-daemon > /dev/null 2>&1 || echo 'runner: cargo build -p sequence-daemon failed; the tests that spawn seqd will fail'",
    // This checkout is the runner's one warm checkout already: the gate runs in it, not in a pool checkout of its own.
    "export VERIFY_NO_POOL=1",
    // A runner gates here: it never sends the gate on to a runner of its own (the Mac names the PC, the PC the Mac).
    "export VERIFY_NO_REMOTE=1",
    "out=$(mktemp)",
    // The peer key lives in the OS keyring, and a Linux runner has no desktop session to hold one: run the gate in a
    // private D-Bus session with an unlocked gnome-keyring, as the Mac's gate has its Keychain.
    ...(cmd ? [
      // `verify test` on the runner (testOnRunner): one command, its output streamed back, its exit code the script's.
      `gate=${q(cmd.map(q).join(" "))}`,
      "if command -v dbus-run-session >/dev/null && command -v gnome-keyring-daemon >/dev/null; then",
      `  dbus-run-session -- bash -c "printf '' | gnome-keyring-daemon --unlock --components=secrets >/dev/null; exec $gate" 2>&1`,
      "else",
      '  bash -c "$gate" 2>&1',
      "fi",
      "code=$?",
      "rm -f \"$out\"",
      "exit $code",
    ] : [
    `gate="node scripts/verify.mjs touched --base ${base}${noCache ? " --no-cache" : ""}${checks === "all" ? "" : ` --checks ${checks}`}"`,
    "if command -v dbus-run-session >/dev/null && command -v gnome-keyring-daemon >/dev/null; then",
    `  dbus-run-session -- bash -c "printf '' | gnome-keyring-daemon --unlock --components=secrets >/dev/null; exec $gate" 2>&1 | tee "$out"`,
    "else",
    `  $gate 2>&1 | tee "$out"`,
    "fi",
    "code=${PIPESTATUS[0]}",
    "report=$(sed -n 's/^.*Report: \\(.*\\.md\\)$/\\1/p' \"$out\" | tail -1)",
    `echo ${REPORT_MARK}`,
    "[ -n \"$report\" ] && cat \"$report\"",
    // The red cargo tests of the run, from its step logs, so the Mac's next preflight runs them first (lastReds).
    `echo ${REDS_MARK}`,
    "[ -n \"$report\" ] && grep -hE '^[[:space:]]*FAIL \\[' \"${report%.md}\"/logs/*cargo-test*.log \"${report%.md}\"/logs/*rust-tests*.log 2>/dev/null",
    "rm -f \"$out\"",
    "exit $code",
    ]),
  ].join("\n");
}

/** Split the runner's output into what it printed while running, the report it sent back, and its red test lines. */
export function splitOutput(text) {
  const i = text.indexOf(`${REPORT_MARK}\n`);
  if (i < 0) return { log: text, report: "", reds: "" };
  const rest = text.slice(i + REPORT_MARK.length + 1), j = rest.indexOf(`${REDS_MARK}\n`);
  return { log: text.slice(0, i), report: j < 0 ? rest : rest.slice(0, j), reds: j < 0 ? "" : rest.slice(j + REDS_MARK.length + 1) };
}

/** Run the gate on the second runner; streams its output through `say` and resolves { code, report }. */
export function runRemote({ cfg, repo, head, base, checks = "all", bundle = "", noCache = false, cmd = null, say = (s) => process.stdout.write(s), ssh = "ssh" }) {
  return new Promise((ok) => {
    const child = spawn(ssh === "ssh" ? sshBin(cfg) : ssh, ["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", cfg.ssh, cfg.shell], { stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
    let out = "", shown = 0;
    const show = () => { const { log } = splitOutput(out); if (log.length > shown && !out.includes(REPORT_MARK)) { say(log.slice(shown)); shown = log.length; } else if (out.includes(REPORT_MARK) && shown < log.length) { say(log.slice(shown)); shown = log.length; } };
    child.stdout.on("data", (d) => { out += d; show(); });
    child.stderr.on("data", (d) => say(String(d)));
    child.on("error", (e) => ok({ code: 127, report: "", reds: "", why: e.message }));
    child.on("close", (code) => { show(); const { report, reds } = splitOutput(out); ok({ code: code ?? 1, report, reds }); });
    child.stdin.end(remoteScript({ cfg, repo, head, base, checks, bundle, noCache, cmd }));
  });
}

/** True when the second runner answers within a few seconds. */
export function remoteUp(cfg, { run = spawnSync } = {}) {
  const r = run(sshBin(cfg), ["-o", "BatchMode=yes", "-o", "ConnectTimeout=4", cfg.ssh, "echo up"], { encoding: "utf8", timeout: 8000, windowsHide: true });
  return r.status === 0 && /up/.test(r.stdout ?? "");
}

/** The runner checkout's origin/main, or "" when it does not answer: the commits a bundle may leave out. */
export function runnerMain(cfg, { run = spawnSync } = {}) {
  const dir = cfg.dir.startsWith("~/") ? `"$HOME"/${q(cfg.dir.slice(2))}` : q(cfg.dir);
  const r = run(sshBin(cfg), ["-o", "BatchMode=yes", "-o", "ConnectTimeout=10", cfg.ssh, cfg.shell], { input: `cd ${dir} && git rev-parse -q --verify refs/remotes/origin/main\n`, encoding: "utf8", timeout: 30000, windowsHide: true });
  return r.status === 0 ? (r.stdout ?? "").trim().split("\n").pop() : "";
}
