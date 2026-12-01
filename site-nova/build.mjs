#!/usr/bin/env node
// Compat shim (ticket #387): the hosted Pages build's stored command still runs
// this file. Before #230 it refreshed the installer copies and built the demo
// into public/app; the demo is retired, so it now only refreshes the installer
// copies in public/ from the repository root and exits. The real site build is
// `npm run build` in site/ (which merges this public/ into site/dist).
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";

const HERE = path.dirname(fileURLToPath(import.meta.url)), ROOT = path.resolve(HERE, "..");
const PUB = path.join(HERE, "public");
for (const n of ["install.sh", "install.ps1"]) {
  const src = path.join(ROOT, n);
  if (fs.existsSync(src)) {
    fs.mkdirSync(PUB, { recursive: true });
    fs.copyFileSync(src, path.join(PUB, n));
  }
}
console.log("site-nova/public refreshed: installer stubs only, the demo is retired");
