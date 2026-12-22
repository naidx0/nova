// Stage only the runtime, the production renderer, its IPC adapter and the Rust pair.
import {
  cpSync,
  mkdirSync,
  renameSync,
  writeFileSync,
  existsSync,
  readFileSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { execFileSync } from "node:child_process";
import executable from "electron";
import { brandExe } from "./exe-icon.mjs";

const [out, bridge, daemon] = process.argv.slice(2);
if (!out || !bridge || !daemon)
  throw Error("Provide a staging directory, bridge and daemon");
const src = dirname(fileURLToPath(import.meta.url));
const mac = process.platform === "darwin";
const win = process.platform === "win32";
const stage = resolve(out);
const suffix = win ? ".exe" : "";
const base = mac ? join(stage, "Nova.app", "Contents") : stage;
const bin = mac ? join(base, "MacOS") : base;
const resources = join(base, mac ? "Resources" : "resources", "app");
const copy = (from, to) =>
  cpSync(from, to, { recursive: true, verbatimSymlinks: true });
if (existsSync(resources)) throw Error("Choose a fresh staging directory");
if (mac) {
  copy(resolve(dirname(executable), "..", ".."), join(stage, "Nova.app"));
  const plist = join(base, "Info.plist");
  for (const [key, value] of Object.entries({
    CFBundleName: "Nova",
    CFBundleIdentifier: "app.sequence.next",
    CFBundleDisplayName: "Nova",
    CFBundleExecutable: "sequence",
    CFBundleIconFile: "nova.icns",
  }))
    execFileSync("plutil", ["-replace", key, "-string", value, plist], {
      windowsHide: true,
    });
  execFileSync("plutil", ["-replace", "CFBundleURLTypes", "-json",
    JSON.stringify([{ CFBundleURLName: "app.sequence.next.room", CFBundleURLSchemes: ["sequence"] }]), plist]);
  copy(join(src, "icons", "nova.icns"), join(base, "Resources", "nova.icns"));
} else copy(dirname(executable), stage);
renameSync(
  join(bin, mac ? "Electron" : "electron" + suffix),
  join(bin, "sequence" + suffix),
);
if (win) {
  const exe = join(bin, "sequence" + suffix);
  writeFileSync(exe, brandExe(readFileSync(exe), readFileSync(join(src, "icons", "nova.ico"))));
}
copy(bridge, join(bin, "seq-bridge" + suffix));
copy(daemon, join(bin, "seqd" + suffix));
mkdirSync(resources, { recursive: true });
for (const f of ["main.cjs", "host.cjs", "connection.cjs", "computers.cjs", "room_links.cjs", "notices.cjs", "preload.cjs", "google.cjs", "preview.cjs", "output.cjs", "teach_capture.cjs", "updater.cjs", "icons", "dist", "node_modules/ws"])
  copy(join(src, f), join(resources, f));
writeFileSync(
  join(resources, "package.json"),
  // The release version (Cargo.toml's workspace), which the in-app update compares against the releases feed.
  JSON.stringify({
    name: "nova",
    productName: "Nova",
    version: /^version\s*=\s*"([^"]+)"/m.exec(readFileSync(join(src, "..", "Cargo.toml"), "utf8"))[1],
    main: "main.cjs",
  }),
);
// Copying Electron.app, renaming its executable and adding seq-bridge and seqd broke Electron's signature, and macOS
// then asked again and again whether to trust sequence and seq-bridge. Once nothing else changes, sign ad hoc again:
// the inner programs first, then the bundle that seals them (its identifier is Info.plist's app.sequence.next).
if (mac) {
  const app = join(stage, "Nova.app");
  const sign = (...args) => execFileSync("codesign", ["--force", ...args], { windowsHide: true });
  sign("--sign", "-", join(bin, "seq-bridge"));
  sign("--sign", "-", join(bin, "seqd"));
  sign("--deep", "--sign", "-", app);
  execFileSync("codesign", ["--verify", "--deep", "--strict", app], { windowsHide: true });
}
