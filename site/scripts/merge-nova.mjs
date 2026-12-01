#!/usr/bin/env node
// After `vite build`: copies what site-nova/public still holds (the installer stubs and the hosting files the stored
// Pages command expects) into dist, never over a file the landing built. So dist/index.html stays the landing.
// Run by `npm run build`; Vercel runs that build (site/vercel.json).
import fs from 'node:fs';
import path from 'node:path';
import url from 'node:url';

/** Copies every file under `src` into `dest` unless `dest` already has it. Returns what it copied and kept. */
export function mergeNova(src, dest) {
  const copied = [];
  const kept = [];
  const walk = (rel) => {
    for (const e of fs.readdirSync(path.join(src, rel), { withFileTypes: true })) {
      const r = path.join(rel, e.name);
      if (e.isDirectory()) walk(r);
      else if (fs.existsSync(path.join(dest, r))) kept.push(r.split(path.sep).join('/'));
      else {
        fs.mkdirSync(path.join(dest, rel), { recursive: true });
        fs.copyFileSync(path.join(src, r), path.join(dest, r));
        copied.push(r.split(path.sep).join('/'));
      }
    }
  };
  walk('');
  return { copied, kept };
}

if (process.argv[1] && path.resolve(process.argv[1]) === url.fileURLToPath(import.meta.url)) {
  const here = path.dirname(url.fileURLToPath(import.meta.url));
  const src = path.resolve(here, '../../site-nova/public');
  const dest = path.resolve(here, '../dist');
  if (!fs.existsSync(path.join(dest, 'index.html'))) throw new Error('dist/index.html is missing: run vite build first');
  const { copied, kept } = mergeNova(src, dest);
  console.log(`site-nova merged: ${copied.length} files copied, ${kept.length} kept from the landing (${kept.join(', ')})`);
}
