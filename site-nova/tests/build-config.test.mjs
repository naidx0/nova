// Deployment build guard: the deployed output is static; nothing reaches for the retired app UI or its build step.
import test from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const SITE = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const ROOT = path.resolve(SITE, "..");

test("site-nova deploys its static public folder with no build step and no app dependency", () => {
  const config = JSON.parse(fs.readFileSync(path.join(SITE, "vercel.json"), "utf8"));
  assert.equal(config.outputDirectory, "public", "Vercel serves the committed site output");
  for (const key of ["installCommand", "buildCommand"]) assert.equal(config[key], undefined, `no ${key}: static output needs none`);
  assert.doesNotMatch(JSON.stringify(config), /app\/ui|build\.mjs/, "no retired app UI wiring");
  // #387: build.mjs exists again as a compat shim for the hosted Pages build, whose
  // stored command still runs it. It must stay a shim: refresh committed content and
  // never reach for the retired app UI or a bundler.
  const shim = path.join(SITE, "build.mjs");
  if (fs.existsSync(shim)) {
    assert.doesNotMatch(fs.readFileSync(shim, "utf8"), /app[\\/]ui|src-tauri|vite|esbuild/, "the shim never rebuilds the retired demo");
  }
});

test("the landing deploy installs its own dependencies only and builds with the merge", () => {
  const live = JSON.parse(fs.readFileSync(path.join(ROOT, "site", "vercel.json"), "utf8"));
  assert.equal(live.installCommand, "npm ci", "installs site/ itself, nothing else");
  assert.equal(live.buildCommand, "npm run build", "tsc + vite + merge-nova via the package script");
  const pkg = JSON.parse(fs.readFileSync(path.join(ROOT, "site", "package.json"), "utf8"));
  assert.match(pkg.scripts.build, /merge-nova\.mjs/, "the build still merges site-nova/public into dist");
});
