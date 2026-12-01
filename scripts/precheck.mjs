import fs from "node:fs";
import { execFileSync } from "node:child_process";
import { CODEMAP, parseCodemap, unitsFromFiles } from "./codemap.mjs";

const git = (...args) => execFileSync("git", args, { encoding: "utf8", maxBuffer: 64 * 1024 * 1024, windowsHide: true }).split("\0").filter(Boolean);
const baseline = new Set(unitsFromFiles(git("ls-tree", "-r", "--name-only", "-z", "origin/main")).map((u) => u.path));
const files = git("ls-files", "-co", "--exclude-standard", "-z").filter((f) => fs.existsSync(f));
const rows = new Map(parseCodemap(fs.readFileSync(CODEMAP, "utf8")).map((r) => [r.path, r.purpose]));
for (const unit of unitsFromFiles(files)) {
  if (baseline.has(unit.path)) continue;
  const purpose = rows.get(unit.path);
  if (!purpose || purpose.startsWith("TODO")) {
    console.log(`${unit.path}: missing or unfinished purpose in ${CODEMAP}`);
    process.exitCode = 1;
  }
}
