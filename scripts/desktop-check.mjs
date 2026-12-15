// The same production build, component suite and isolated launch locally and in CI.
import { spawnSync } from "node:child_process";
import { fileURLToPath } from "node:url";
import { existsSync } from "node:fs";
const root = fileURLToPath(new URL("../", import.meta.url));
// Both Electron and the headless tests launch target/debug relative to this checkout.
const env = { ...process.env, CARGO_TARGET_DIR: fileURLToPath(new URL("../target", import.meta.url)) };
function check(bin, ...args) {
  if (bin === "npm" && process.platform === "win32") {
    // All arguments here are fixed by this script.
    args = ["/d","/c",["npm.cmd",...args].join(" ")];
    bin = "cmd.exe";
  }
  const result = spawnSync(bin, args, {
    cwd: root,
    env,
    windowsHide: true,
    stdio: "inherit",
  });
  if (result.error) throw result.error;
  if (result.status !== 0) process.exit(result.status ?? 1);
}
if (!existsSync(root + "desktop/node_modules") || process.env.CI)
  check("npm", "ci", "--prefix", "desktop");
check("npm", "run", "build", "--prefix", "desktop");
check("npm", "test", "--prefix", "desktop");
check(
  "cargo",
  "build",
  "--locked",
  "-p",
  "seq-bridge",
  "-p",
  "sequence-daemon",
);
check("node", "--test", "crates/seq-bridge/tests/desktop.mjs");
check("npm", "run", "capture", "--prefix", "desktop");
