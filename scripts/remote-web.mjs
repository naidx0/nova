#!/usr/bin/env node
// Builds the phone page: crates/seq-remote as WebAssembly with its JavaScript, into desktop/go/dist (never committed),
// then target/phone-page. Needs the wasm32-unknown-unknown target, a clang that can aim at it (ring has C in it) and the
// wasm-bindgen CLI of the version in Cargo.lock.
import { spawnSync } from "node:child_process";
import { existsSync, readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
const root = fileURLToPath(new URL("../", import.meta.url));
const lock = readFileSync(root + "Cargo.lock", "utf8");
const version = /name = "wasm-bindgen"\r?\nversion = "([^"]+)"/.exec(lock)[1];
const llvm = [process.env.LLVM_BIN, "C:/Program Files/LLVM/bin", "/opt/homebrew/opt/llvm/bin", "/usr/local/opt/llvm/bin"]
  .find((dir) => dir && (existsSync(dir + "/clang") || existsSync(dir + "/clang.exe")));
const exe = process.platform === "win32" ? ".exe" : "";
const env = { ...process.env };
if (llvm) {
  env.CC_wasm32_unknown_unknown ??= `${llvm}/clang${exe}`;
  env.AR_wasm32_unknown_unknown ??= `${llvm}/llvm-ar${exe}`;
}
function run(bin, args, cwd = root) {
  const r = spawnSync(bin, args, { cwd, env, stdio: "inherit", windowsHide: true });
  if (r.error) throw new Error(`${bin}: ${r.error.message}`);
  if (r.status) process.exit(r.status);
}
const bindgen = process.env.WASM_BINDGEN || "wasm-bindgen";
const found = spawnSync(bindgen, ["--version"], { encoding: "utf8", windowsHide: true });
if (!found.stdout?.includes(version)) {
  console.error(`remote-web: needs wasm-bindgen ${version} (cargo install wasm-bindgen-cli --version ${version} --locked), found ${found.stdout?.trim() || "none"}`);
  process.exit(1);
}
run("cargo", ["build", "--locked", "--release", "-p", "seq-remote", "--target", "wasm32-unknown-unknown"]);
const out = process.env.CARGO_TARGET_DIR ? process.env.CARGO_TARGET_DIR.replace(/\/?$/, "/") : root + "target/";
run(bindgen, ["--target", "web", "--out-dir", root + "desktop/go/dist", out + "wasm32-unknown-unknown/release/seq_remote.wasm"]);
if (!process.argv.includes("--wasm-only"))
  run(process.execPath, [root + "desktop/node_modules/vite/bin/vite.js", "build", "--config", "vite.go.config.ts"], root + "desktop");
