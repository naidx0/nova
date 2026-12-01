// Runs the js-lib-to-app check against a throwaway copy of work/ with the reference app laid over it, or against work/ as shipped.
//   node scripts/bench-tasks-app/js-lib-to-app/run-check.mjs reference     expect exit 0
//   node scripts/bench-tasks-app/js-lib-to-app/run-check.mjs fixture       expect exit 1 (nothing to run: no APP.md)
// The bench itself runs check.mjs in the agent's run folder; this is only the proof that the check discriminates.
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url));

/** Copies work/ (and, for "reference", reference/ over it) to a temp folder, runs check.mjs there and removes the folder.
 *  `mutate(dir)` may change the copy first (the tests break the reference in one way at a time to see the check notice). */
export function runCheck(which, { env = process.env, inherit = false, mutate = null } = {}) {
  if (!["reference", "fixture"].includes(which)) throw new Error(`usage: run-check.mjs reference|fixture (got ${which})`);
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), `lib-to-app-${which}-`));
  try {
    fs.cpSync(path.join(HERE, "work"), dir, { recursive: true });
    if (which === "reference") {
      fs.cpSync(path.join(HERE, "reference"), dir, { recursive: true });
      // An autocrlf checkout writes the reference app with CRLF; the tests' mutations match LF text (multi-line replaces), so the
      // copy the check runs on is LF whatever the checkout did.
      for (const f of fs.readdirSync(path.join(HERE, "reference"))) {
        const copy = path.join(dir, f);
        fs.writeFileSync(copy, fs.readFileSync(copy, "utf8").replace(/\r\n/g, "\n"));
      }
    }
    if (mutate) mutate(dir);
    const r = spawnSync(process.execPath, [path.join(HERE, "check.mjs")], { cwd: dir, encoding: "utf8", env, windowsHide: true, stdio: inherit ? ["ignore", "inherit", "inherit"] : "pipe", timeout: 120_000 });
    return { status: r.status, output: (r.stdout ?? "") + (r.stderr ?? "") };
  } finally { fs.rmSync(dir, { recursive: true, force: true }); }
}

if (process.argv[1] && path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)) process.exit(runCheck(process.argv[2], { inherit: true }).status ?? 1);
