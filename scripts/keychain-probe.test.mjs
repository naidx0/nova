import { test } from "node:test";
import assert from "node:assert/strict";
import { ENTRY_POINTS, INTERPOSER, parseLog, plainEnv, runnerVar, selfTest, testName, verdict } from "./keychain-probe.mjs";

const LOG = [
  "LOADED pid 10 argv /t/deps/seq_shell-0123456789abcdef --exact live::tests::quiet --nocapture",
  "LOADED pid 11 argv /t/deps/seq_shell-0123456789abcdef --exact live::tests::asks --nocapture",
  "CALL SecItemCopyMatching pid 11 argv /t/deps/seq_shell-0123456789abcdef --exact live::tests::asks --nocapture",
  "0   keychain-probe.dylib  0x1 hit + 1",
  "CALL SecItemDelete pid 11 argv /t/deps/seq_shell-0123456789abcdef --exact live::tests::asks --nocapture",
  "",
].join("\n");

test("the log names each process and each Keychain call with its test", () => {
  const p = parseLog(LOG);
  assert.equal(p.loaded, 2);
  assert.deepEqual(p.calls.map((c) => [c.fn, c.pid]), [["SecItemCopyMatching", 11], ["SecItemDelete", 11]]);
  assert.equal(testName(p.calls[0].argv), "seq_shell live::tests::asks");
  assert.equal(testName("/usr/local/bin/seqd --data /x"), "seqd");
});

test("a call fails the run, a quiet run passes, and a run the probe never loaded in proves nothing", () => {
  assert.deepEqual(verdict(parseLog(LOG)), ["seq_shell live::tests::asks: SecItemCopyMatching, SecItemDelete"]);
  assert.deepEqual(verdict(parseLog(LOG.split("\n").filter((l) => l.startsWith("LOADED")).join("\n"))), []);
  assert.match(verdict(parseLog(""))[0], /proves nothing/);
  // A call that lands inside another process's line still counts.
  assert.equal(parseLog("LOADED pid 1 argv /t/a --exact x" + "CALL SecItemDelete pid 2 argv /t/b --exact y\n").calls.length, 1);
});

test("every entry point is interposed, and the run is a plain developer's (no debug profile, no ask for the real keyring)", () => {
  for (const f of ENTRY_POINTS) assert.match(INTERPOSER, new RegExp(`SWAP\\(\\w+, ${f}\\)`), f);
  const env = plainEnv({ PATH: "/bin", SEQUENCE_DEBUG_PROFILE: "/p", SEQUENCE_DEBUG_PORT: "1", SEQUENCE_TEST_OS_KEYRING: "1" }, { KCPROBE_LOG: "/l" });
  assert.deepEqual(env, { PATH: "/bin", KCPROBE_LOG: "/l" });
  assert.equal(runnerVar("aarch64-apple-darwin"), "CARGO_TARGET_AARCH64_APPLE_DARWIN_RUNNER");
});

test("self-test: a program that asks the Keychain is caught before the Keychain is reached; one that does not is not", { skip: process.platform !== "darwin" && "macOS only: the probe intercepts Security.framework" }, () => {
  const { caught, quiet } = selfTest();
  assert.equal(caught.loaded, 1);
  assert.deepEqual(caught.calls.map((c) => c.fn), ["SecItemCopyMatching"]);
  assert.equal(quiet.loaded, 1, "the probe loaded in the quiet program too (a zero there would prove nothing)");
  assert.deepEqual(quiet.calls, []);
});
