#!/usr/bin/env node
// Runs a cargo test command on macOS with the Keychain's entry points intercepted, and fails when any test process
// calls one. The interposer logs each call with the process's arguments (nextest names the test there) and answers
// "not found" without reaching the Keychain, so the run itself never touches the person's items or raises a dialog.
// It reaches the test binaries through a cargo target runner, a small compiled program: macOS drops DYLD_* variables
// at any system binary (a shell script, /usr/bin/env), so a test's child started through /bin/sh is not covered.
// The debug variables and SEQUENCE_TEST_OS_KEYRING are taken out, so the run is a plain developer's run.
// Usage: node scripts/keychain-probe.mjs [--log FILE] -- cargo nextest run --workspace ...
//        node scripts/keychain-probe.mjs --self-test   (a program that calls the Keychain is caught, one that does not is not)
import { spawnSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

/** The Keychain entry points the interposer answers in place of Security.framework. */
export const ENTRY_POINTS = [
  "SecItemCopyMatching",
  "SecItemAdd",
  "SecItemUpdate",
  "SecItemDelete",
  "SecKeychainFindGenericPassword",
  "SecKeychainAddGenericPassword",
];

export const INTERPOSER = String.raw`
#include <CoreFoundation/CoreFoundation.h>
#include <Security/Security.h>
#include <crt_externs.h>
#include <execinfo.h>
#include <fcntl.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <unistd.h>
#pragma clang diagnostic ignored "-Wdeprecated-declarations"
static void line(const char *head) {
  const char *p = getenv("KCPROBE_LOG");
  int fd = p ? open(p, O_WRONLY | O_CREAT | O_APPEND, 0644) : 2;
  if (fd < 0) return;
  char b[4096];
  size_t n = snprintf(b, sizeof b, "%s pid %d argv", head, getpid());
  char **av = *_NSGetArgv();
  for (int i = 0; i < *_NSGetArgc() && n < sizeof b - 2; i++) n += snprintf(b + n, sizeof b - 1 - n, " %s", av[i]);
  if (n > sizeof b - 2) n = sizeof b - 2;
  b[n++] = '\n';
  write(fd, b, n); // one write per line: processes append to one log at once
  if (strncmp(head, "CALL", 4) == 0) { void *f[48]; backtrace_symbols_fd(f, backtrace(f, 48), fd); }
  if (fd != 2) close(fd);
}
static void hit(const char *what) { char h[96]; snprintf(h, sizeof h, "CALL %s", what); line(h); }
__attribute__((constructor)) static void loaded(void) { if (getenv("KCPROBE_LOG")) line("LOADED"); }
static OSStatus copy_(CFDictionaryRef q, CFTypeRef *r) { hit("SecItemCopyMatching"); if (r) *r = NULL; return errSecItemNotFound; }
static OSStatus add_(CFDictionaryRef q, CFTypeRef *r) { hit("SecItemAdd"); if (r) *r = NULL; return errSecInteractionNotAllowed; }
static OSStatus update_(CFDictionaryRef q, CFDictionaryRef a) { hit("SecItemUpdate"); return errSecItemNotFound; }
static OSStatus delete_(CFDictionaryRef q) { hit("SecItemDelete"); return errSecItemNotFound; }
static OSStatus find_(CFTypeRef k, UInt32 a, const char *b, UInt32 c, const char *d, UInt32 *e, void **f, SecKeychainItemRef *g) { hit("SecKeychainFindGenericPassword"); return errSecItemNotFound; }
static OSStatus addg_(SecKeychainRef k, UInt32 a, const char *b, UInt32 c, const char *d, UInt32 e, const void *f, SecKeychainItemRef *g) { hit("SecKeychainAddGenericPassword"); return errSecInteractionNotAllowed; }
#define SWAP(mine, theirs) __attribute__((used)) static struct { const void *a; const void *b; } swap_##mine __attribute__((section("__DATA,__interpose"))) = { (const void *)mine, (const void *)theirs };
SWAP(copy_, SecItemCopyMatching)
SWAP(add_, SecItemAdd)
SWAP(update_, SecItemUpdate)
SWAP(delete_, SecItemDelete)
SWAP(find_, SecKeychainFindGenericPassword)
SWAP(addg_, SecKeychainAddGenericPassword)
`;

const RUNNER = String.raw`
#include <stdio.h>
#include <stdlib.h>
#include <unistd.h>
int main(int argc, char **argv) {
  if (argc < 2) return 2;
  setenv("DYLD_INSERT_LIBRARIES", PROBE_DYLIB, 1);
  execv(argv[1], argv + 1);
  perror("execv");
  return 127;
}
`;

// The self-test's two programs: one looks up an item no one has (caught before the Keychain is asked), one never asks.
const CALLS = String.raw`
#include <Security/Security.h>
int main(void) {
  const void *k[] = { kSecClass, kSecAttrService, kSecReturnData };
  const void *v[] = { kSecClassGenericPassword, CFSTR("nova-keychain-probe-self-test"), kCFBooleanTrue };
  CFDictionaryRef q = CFDictionaryCreate(NULL, k, v, 3, &kCFTypeDictionaryKeyCallBacks, &kCFTypeDictionaryValueCallBacks);
  CFTypeRef r = NULL;
  return SecItemCopyMatching(q, &r) == errSecItemNotFound ? 0 : 1;
}
`;
const QUIET = "int main(void) { return 0; }\n";

/** The log's process count and its calls: { loaded, calls: [{ fn, pid, argv }] }. */
export function parseLog(text) {
  let loaded = 0;
  const calls = [];
  for (const l of text.split("\n")) {
    if (l.startsWith("LOADED pid ")) loaded++;
    const m = /CALL (Sec\S+) pid (\d+) argv (.*)$/.exec(l);
    if (m) calls.push({ fn: m[1], pid: Number(m[2]), argv: m[3] });
  }
  return { loaded, calls };
}

/** The test a process ran, from its arguments: nextest passes `--exact <name>`; else the program's path. */
export function testName(argv) {
  const parts = argv.trim().split(/\s+/);
  const i = parts.indexOf("--exact");
  const bin = (parts[0] ?? "").split("/").pop();
  return i >= 0 && parts[i + 1] ? `${bin.replace(/-[0-9a-f]{16}$/, "")} ${parts[i + 1]}` : bin;
}

/** What the run proves: a failure line for each test that called the Keychain, or for a probe that never loaded. */
export function verdict({ loaded, calls }) {
  if (loaded === 0) return ["the interposer loaded in no process: the run proves nothing"];
  const by = new Map();
  for (const c of calls) {
    const k = testName(c.argv);
    by.set(k, new Set([...(by.get(k) ?? []), c.fn]));
  }
  return [...by].map(([t, fns]) => `${t}: ${[...fns].join(", ")}`);
}

/** The cargo variable that names a target runner for this host (`CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER`). */
export function runnerVar(host) {
  return `CARGO_TARGET_${host.toUpperCase().replace(/[-.]/g, "_")}_RUNNER`;
}

function cc(dir, name, src, extra) {
  const c = join(dir, `${name}.c`);
  writeFileSync(c, src);
  const r = spawnSync("clang", [...extra, "-o", join(dir, name), c, "-framework", "Security", "-framework", "CoreFoundation"], { encoding: "utf8", windowsHide: true });
  if (r.status !== 0) throw new Error(`clang ${name}: ${r.stderr || r.error}`);
  return join(dir, name);
}

/** Builds the interposer and the runner in `dir`: { dylib, runner }. */
export function build(dir) {
  const dylib = cc(dir, "keychain-probe.dylib", INTERPOSER, ["-dynamiclib", "-w"]);
  const runner = cc(dir, "keychain-probe-run", RUNNER, [`-DPROBE_DYLIB="${dylib}"`]);
  return { dylib, runner };
}

/** A plain developer's environment: no debug profile or port, and no ask for the real keyring. */
export function plainEnv(env, extra) {
  const out = { ...env, ...extra };
  for (const k of ["SEQUENCE_DEBUG_PROFILE", "SEQUENCE_DEBUG_PORT", "SEQUENCE_TEST_OS_KEYRING", "DYLD_INSERT_LIBRARIES"]) delete out[k];
  return out;
}

/** Runs one program through the runner with a fresh log; returns the parsed log. */
function probeOne(dir, runner, program) {
  const log = join(dir, `${program.split("/").pop()}.log`);
  rmSync(log, { force: true });
  const r = spawnSync(runner, [program], { env: plainEnv(process.env, { KCPROBE_LOG: log }), encoding: "utf8", windowsHide: true });
  if (r.status !== 0) throw new Error(`${program} exited ${r.status}: ${r.stderr}`);
  return parseLog(existsSync(log) ? readFileSync(log, "utf8") : "");
}

/** The self-test: the program that calls the Keychain is caught once, the quiet one loads the probe and is not. */
export function selfTest() {
  const dir = mkdtempSync(join(tmpdir(), "nova-keychain-probe-"));
  try {
    const { runner } = build(dir);
    const caught = probeOne(dir, runner, cc(dir, "calls", CALLS, []));
    const quiet = probeOne(dir, runner, cc(dir, "quiet", QUIET, []));
    return { caught, quiet };
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

function main(argv) {
  if (process.platform !== "darwin") {
    console.error("keychain-probe: macOS only (it intercepts Security.framework)");
    return 2;
  }
  if (argv[0] === "--self-test") {
    const { caught, quiet } = selfTest();
    const ok = caught.calls.length === 1 && caught.calls[0].fn === "SecItemCopyMatching" && quiet.loaded === 1 && quiet.calls.length === 0;
    console.log(`keychain-probe self-test: caught ${caught.calls.length} call(s) from the program that asks, ${quiet.calls.length} from the one that does not`);
    return ok ? 0 : 1;
  }
  let log = null;
  const dash = argv.indexOf("--");
  const own = dash >= 0 ? argv.slice(0, dash) : [];
  const cmd = dash >= 0 ? argv.slice(dash + 1) : argv;
  for (let i = 0; i < own.length; i++) if (own[i] === "--log") log = own[++i];
  if (cmd.length === 0) {
    console.error("usage: node scripts/keychain-probe.mjs [--log FILE] -- cargo nextest run ...");
    return 2;
  }
  const dir = mkdtempSync(join(tmpdir(), "nova-keychain-probe-"));
  try {
    const { runner } = build(dir);
    const kept = log !== null;
    log ??= join(dir, "probe.log");
    rmSync(log, { force: true });
    const host = /host: (\S+)/.exec(spawnSync("rustc", ["-vV"], { encoding: "utf8", windowsHide: true }).stdout ?? "")?.[1];
    if (!host) throw new Error("rustc -vV named no host");
    const r = spawnSync(cmd[0], cmd.slice(1), { stdio: "inherit", windowsHide: true, env: plainEnv(process.env, { KCPROBE_LOG: log, [runnerVar(host)]: runner }) });
    const parsed = parseLog(existsSync(log) ? readFileSync(log, "utf8") : "");
    const bad = verdict(parsed);
    const where = kept ? `log ${log}` : "pass --log FILE to keep the log";
    console.log(`keychain-probe: ${parsed.loaded} processes probed, ${parsed.calls.length} Keychain call(s); ${where}`);
    for (const b of bad) console.log(`keychain-probe: ${b}`);
    if (bad.length) return 1;
    return r.status ?? 1;
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
}

if (process.argv[1] === fileURLToPath(import.meta.url)) process.exit(main(process.argv.slice(2)));
