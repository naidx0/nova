#!/usr/bin/env node
// The one command that makes Nova's release key, run once by the maintainer on the Mac that builds releases
// (docs/SIGNING.md):
//
//   node scripts/release-key.mjs [--replace]
//
// It makes an ed25519 key pair in memory, hands the private key's seed to the keychain tool (/usr/bin/security) on its
// standard input only, as one generic-password item in the login keychain, and prints the public key, which goes into
// RELEASE_KEYS in crates/seq-shell/src/update.rs. The seed is never an argument, an environment variable, a file or a
// line on the terminal. It refuses when the item exists, unless --replace.
import { generateKeyPairSync } from "node:crypto";
import { spawnSync } from "node:child_process";
import path from "node:path";
import { fileURLToPath } from "node:url";

/** The keychain tool, by absolute path: a `security` earlier on PATH is never run. */
export const KEYCHAIN = "/usr/bin/security";
/** The release key's item in the login keychain. */
export const ITEM = { service: "nova-release-key", account: "nova" };
/** What runs when nothing is handed in; a test hands in a stand-in tool and its own generator. */
export const DEFAULTS = { tool: KEYCHAIN, generate: () => generateKeyPairSync("ed25519") };

const raw = (key, type) => key.export({ format: "der", type }).subarray(-32);

/** Makes the key, stores it and prints its public half; returns the exit code. */
export function main(argv, opts = {}) {
  const { tool, generate } = { ...DEFAULTS, ...opts };
  const fail = (s) => {
    process.stderr.write(`release-key: ${s}\n`);
    return 1;
  };
  const replace = argv.includes("--replace");
  if (argv.some((a) => a !== "--replace")) return fail("usage: node scripts/release-key.mjs [--replace]");
  const found = spawnSync(tool, ["find-generic-password", "-s", ITEM.service, "-a", ITEM.account], { stdio: "ignore", windowsHide: true });
  if (found.error) return fail(`could not run ${tool}: ${found.error.message}`);
  if (found.status === 0 && !replace) {
    return fail(`your keychain already holds ${ITEM.service}. Run with --replace to make a new key; every Nova then needs its public key (docs/SIGNING.md).`);
  }
  if (found.status !== 0 && found.status !== 44) return fail(`could not read the keychain (${tool} exited ${found.status ?? found.signal}).`);
  const { publicKey, privateKey } = generate();
  const seed = raw(privateKey, "pkcs8");
  const hex = seed.toString("hex");
  const line = `add-generic-password -a ${ITEM.account} -s ${ITEM.service} -w ${hex} -T ""${replace ? " -U" : ""}\n`;
  const put = spawnSync(tool, ["-i"], { input: line, encoding: "utf8", stdio: ["pipe", "pipe", "pipe"], windowsHide: true });
  seed.fill(0);
  if (put.status !== 0) {
    const said = `${put.stderr ?? ""}`.split(new RegExp(hex, "gi")).join("<key>").trim().split("\n").pop();
    return fail(`the keychain tool did not store the key (exit ${put.status ?? put.signal}): ${said}`);
  }
  process.stdout.write(`${raw(publicKey, "spki").toString("hex")}\n`);
  process.stdout.write(`The private key is in your login keychain as ${ITEM.service} (account ${ITEM.account}), and nowhere else.\n`);
  process.stdout.write("Put the public key above in RELEASE_KEYS (crates/seq-shell/src/update.rs). macOS asks once, the first time a release is signed.\n");
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = main(process.argv.slice(2));
