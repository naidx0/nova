#!/usr/bin/env node
// The one command that makes Nova's release key, run once by the maintainer on the Mac that builds releases
// (docs/SIGNING.md):
//
//   node scripts/release-key.mjs [--replace] [--item <name>]
//
// It makes an ed25519 key pair in memory, hands the private key's seed to the keychain tool (/usr/bin/security) on its
// standard input only, as one generic-password item in the login keychain whose comment is the public key, and prints
// the public key, which goes into RELEASE_KEYS in crates/seq-shell/src/update.rs. The seed is never an argument, an
// environment variable, a file or a line on the terminal. It refuses when the item exists, unless --replace; --item
// names another item (letters, digits, `_`, `.` and `-`, never first a `-`), for a rotation. It prints the public key
// only once the keychain's item carries it (read from the item's attributes, never its secret, so macOS shows no
// dialog), and never the keychain tool's own words.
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
  let [replace, service] = [false, ITEM.service];
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--replace") replace = true;
    else if (argv[i] === "--item" && /^\w[\w.-]*$/.test(argv[i + 1] ?? "")) service = argv[++i];
    else return fail("usage: node scripts/release-key.mjs [--replace] [--item <name>]");
  }
  // The item's attributes only (no -w): its secret is never read, so macOS asks nothing.
  const look = () => spawnSync(tool, ["find-generic-password", "-s", service, "-a", ITEM.account], { encoding: "utf8", stdio: ["ignore", "pipe", "ignore"], windowsHide: true });
  const found = look();
  if (found.error) return fail(`could not run ${tool}: ${found.error.message}`);
  if (found.status === 0 && !replace) {
    return fail(`your keychain already holds ${service}. Run with --replace to make a new key; every Nova then needs its public key (docs/SIGNING.md).`);
  }
  if (found.status !== 0 && found.status !== 44) return fail(`could not read the keychain (${tool} exited ${found.status ?? found.signal}).`);
  const { publicKey, privateKey } = generate();
  const pub = raw(publicKey, "spki").toString("hex");
  const seed = raw(privateKey, "pkcs8");
  const hex = seed.toString("hex");
  const line = `add-generic-password -a ${ITEM.account} -s ${service} -w ${hex} -j ${pub} -T ""${replace ? " -U" : ""}\n`;
  const put = spawnSync(tool, ["-i"], { input: line, stdio: ["pipe", "ignore", "ignore"], windowsHide: true });
  seed.fill(0);
  if (put.status !== 0) return fail(`the keychain tool did not store the key (exit ${put.status ?? put.signal}).`);
  const kept = look();
  if (kept.status !== 0 || !(kept.stdout ?? "").includes(`"icmt"<blob>="${pub}"`)) {
    return fail(`the keychain tool said it stored the key, but ${service} in your keychain is not it (exit ${kept.status ?? kept.signal}).`);
  }
  process.stdout.write(`${pub}\n`);
  process.stdout.write(`The private key is in your login keychain as ${service} (account ${ITEM.account}), and nowhere else.\n`);
  process.stdout.write("Put the public key above in RELEASE_KEYS (crates/seq-shell/src/update.rs). macOS asks once, the first time a release is signed.\n");
  return 0;
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exitCode = main(process.argv.slice(2));
