// scripts/install-node.sh, run from a local folder of fake builds (the real installs are proved on Linux distros by
// scripts/test-install-node.sh). Here: --no-start installs the binary and nothing else.
import { test } from "node:test";
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdtempSync, mkdirSync, rmSync, existsSync, writeFileSync, chmodSync, readFileSync } from "node:fs";
import { createHash } from "node:crypto";
import { tmpdir } from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SCRIPT = path.join(path.dirname(fileURLToPath(import.meta.url)), "install-node.sh");

test("scripts/install-node.sh parses", () => {
  assert.equal(spawnSync("sh", ["-n", SCRIPT], { windowsHide: true }).status, 0);
});

// Nov 22 2026: `--no-start` made ~/sequence-work and said "kept running by launchd" although nothing was started. An
// install that starts nothing makes no work folder and says it is not started.
test("--no-start installs seq-node only: no work folder, and it says it is not started", { skip: process.platform === "win32" }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-node-"));
  try {
    const rel = path.join(dir, "rel");
    const home = path.join(dir, "home");
    const prefix = path.join(dir, "bin");
    mkdirSync(home);
    for (const triple of ["aarch64-apple-darwin", "x86_64-apple-darwin", "aarch64-unknown-linux-musl", "x86_64-unknown-linux-musl"]) {
      const stage = path.join(dir, "stage", `seq-node-${triple}`);
      mkdirSync(stage, { recursive: true });
      writeFileSync(path.join(stage, "seq-node"), "#!/bin/sh\necho seq-node 0.0.0\n");
      chmodSync(path.join(stage, "seq-node"), 0o755);
      mkdirSync(rel, { recursive: true });
      const asset = path.join(rel, `seq-node-${triple}.tar.gz`);
      assert.equal(spawnSync("tar", ["-czf", asset, "-C", path.join(dir, "stage"), `seq-node-${triple}`], { windowsHide: true }).status, 0);
      const sum = createHash("sha256").update(readFileSync(asset)).digest("hex");
      writeFileSync(`${asset}.sha256`, `${sum}  seq-node-${triple}.tar.gz\n`);
    }
    const r = spawnSync("sh", [SCRIPT, "--no-start", "--prefix", prefix], {
      encoding: "utf8",
      windowsHide: true,
      env: { ...process.env, HOME: home, SEQ_NODE_BASE_URL: `file://${rel}` },
    });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    assert.ok(existsSync(path.join(prefix, "seq-node")), "the binary is installed");
    assert.ok(!existsSync(path.join(home, "sequence-work")), "no work folder for a node that is not started");
    assert.match(r.stdout, /not started/);
    assert.doesNotMatch(r.stdout, /kept running by/);
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

// Phase 2 SSH linking: `exec 3<&0` keeps SSH stdin open across the install script's download pipe. With no tty, the
// script must still run seq-node on fd 3, with --join as clean argv, so Nova can write yes after the pairing number
// matches. launchctl is faked: this test never touches the person's agent.
test("fd 3 carries the non-interactive pairing yes across the install pipe", { skip: process.platform === "win32" }, () => {
  const dir = mkdtempSync(path.join(tmpdir(), "install-node-ssh-"));
  try {
    const rel = path.join(dir, "rel");
    const home = path.join(dir, "home");
    const prefix = path.join(dir, "bin");
    const shim = path.join(dir, "shim");
    const nodeout = path.join(dir, "node");
    mkdirSync(home);
    mkdirSync(shim);
    mkdirSync(nodeout);
    for (const triple of ["aarch64-apple-darwin", "x86_64-apple-darwin", "aarch64-unknown-linux-musl", "x86_64-unknown-linux-musl"]) {
      const stage = path.join(dir, "stage", `seq-node-${triple}`);
      mkdirSync(stage, { recursive: true });
      writeFileSync(path.join(stage, "seq-node"), `#!/bin/sh
if [ "$1" = "--version" ]; then echo seq-node 0.0.0; exit 0; fi
printf '%s\\n' "$@" > "${nodeout}/argv"
cat > "${nodeout}/stdin"
`);
      chmodSync(path.join(stage, "seq-node"), 0o755);
      mkdirSync(rel, { recursive: true });
      const asset = path.join(rel, `seq-node-${triple}.tar.gz`);
      assert.equal(spawnSync("tar", ["-czf", asset, "-C", path.join(dir, "stage"), `seq-node-${triple}`], { windowsHide: true }).status, 0);
      const sum = createHash("sha256").update(readFileSync(asset)).digest("hex");
      writeFileSync(`${asset}.sha256`, `${sum}  seq-node-${triple}.tar.gz\n`);
    }
    for (const ctl of ["launchctl", "systemctl", "loginctl"]) {
      writeFileSync(path.join(shim, ctl), "#!/bin/sh\nprintf '%s\\n' \"$@\" >> \"" + path.join(nodeout, ctl) + "\"\n");
      chmodSync(path.join(shim, ctl), 0o755);
    }
    const command = `exec 3<&0; cat "${SCRIPT}" | sh -s -- --join K7M2QX --accept-notice --prefix "${prefix}"`;
    const r = spawnSync("sh", ["-c", command], {
      input: "yes\n",
      encoding: "utf8",
      windowsHide: true,
      env: { ...process.env, HOME: home, PATH: `${shim}:${process.env.PATH}`, SEQ_NODE_BASE_URL: `file://${rel}` },
    });
    assert.equal(r.status, 0, r.stdout + r.stderr);
    const argv = readFileSync(path.join(nodeout, "argv"), "utf8").trimEnd().split("\n");
    const join = argv.indexOf("--join");
    assert.notEqual(join, -1, argv.join(" "));
    assert.equal(argv[join + 1], "K7M2QX", "the code is one clean argument, never embedded quote characters");
    assert.equal(readFileSync(path.join(nodeout, "stdin"), "utf8"), "yes\n");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});
