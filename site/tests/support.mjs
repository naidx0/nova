/**
 * What the site's tests share: where things are, a way to load a TypeScript module, a parser for the
 * Cloudflare `_redirects` file, and a static server that answers the way Pages answers `dist`
 * (pretty URLs, the redirects, a 404 for everything else).
 */
import fs from 'node:fs';
import http from 'node:http';
import os from 'node:os';
import path from 'node:path';
import url from 'node:url';
import { build } from 'esbuild';

export const SITE = path.resolve(path.dirname(url.fileURLToPath(import.meta.url)), '..');
export const ROOT = path.resolve(SITE, '..');
export const NOVA = path.join(ROOT, 'site-nova');
export const DIST = path.join(SITE, 'dist');
export const BOOK = path.join(ROOT, 'docs/brand/concepts/good-company');

/** Every file under `dir`, as paths relative to it with forward slashes. */
export function walk(dir, rel = '') {
  const out = [];
  for (const e of fs.readdirSync(path.join(dir, rel), { withFileTypes: true })) {
    const r = rel ? `${rel}/${e.name}` : e.name;
    if (e.isDirectory()) out.push(...walk(dir, r));
    else out.push(r);
  }
  return out;
}

/** Bundles `export * from '<spec>'` (a module under site/src, by its `@/` name) for Node and imports it. */
export async function load(spec) {
  const cache = path.join(SITE, 'node_modules', '.cache');
  fs.mkdirSync(cache, { recursive: true });
  const outfile = path.join(fs.mkdtempSync(path.join(cache, 'site-test-')), 'entry.mjs');
  await build({
    stdin: { contents: `export * from '${spec}';`, resolveDir: SITE, loader: 'ts' },
    bundle: true,
    format: 'esm',
    platform: 'node',
    outfile,
    alias: { '@': path.join(SITE, 'src') },
    loader: { '.json': 'json' },
    jsx: 'automatic',
    logLevel: 'silent',
  });
  return import(url.pathToFileURL(outfile).href);
}

/** The rules in a Cloudflare `_redirects` file: [{ from, to, status }]. Comments and blank lines are skipped. */
export function parseRedirects(text) {
  const rules = [];
  for (const line of text.split(/\r?\n/)) {
    const t = line.trim();
    if (!t || t.startsWith('#')) continue;
    const [from, to, status = '301'] = t.split(/\s+/);
    rules.push({ from, to, status: Number(status) });
  }
  return rules;
}

/** The rule a path meets, the way Pages matches: exact, or a trailing `*` that takes the rest. */
export function redirectFor(rules, pathname) {
  return rules.find((r) => (r.from.endsWith('/*') ? pathname.startsWith(r.from.slice(0, -1)) : r.from === pathname)) ?? null;
}

const TYPES = {
  '.html': 'text/html; charset=utf-8',
  '.js': 'text/javascript',
  '.css': 'text/css',
  '.svg': 'image/svg+xml',
  '.png': 'image/png',
  '.mp4': 'video/mp4',
  '.webp': 'image/webp',
  '.jpg': 'image/jpeg',
  '.ico': 'image/x-icon',
  '.woff2': 'font/woff2',
  '.json': 'application/json',
  '.webmanifest': 'application/manifest+json',
  '.txt': 'text/plain',
};

/** Serves `dir` on a free local port the way Pages serves it. Returns { origin, close }. */
export async function serve(dir = DIST) {
  const rules = fs.existsSync(path.join(dir, '_redirects')) ? parseRedirects(fs.readFileSync(path.join(dir, '_redirects'), 'utf8')) : [];
  const server = http.createServer((req, res) => {
    const pathname = decodeURIComponent(new URL(req.url, 'http://x').pathname);
    const rule = redirectFor(rules, pathname);
    if (rule) {
      res.writeHead(rule.status, { location: rule.to }).end();
      return;
    }
    const clean = path.posix.normalize(pathname);
    const tries = clean.endsWith('/') ? [`${clean}index.html`] : [clean, `${clean}.html`];
    for (const t of tries) {
      const file = path.join(dir, t);
      if (file.startsWith(dir) && fs.existsSync(file) && fs.statSync(file).isFile()) {
        res.writeHead(200, { 'content-type': TYPES[path.extname(file)] ?? 'application/octet-stream' });
        fs.createReadStream(file).pipe(res);
        return;
      }
    }
    res.writeHead(404, { 'content-type': 'text/plain' }).end('not found');
  });
  await new Promise((ok) => server.listen(0, '127.0.0.1', ok));
  return { origin: `http://127.0.0.1:${server.address().port}`, close: () => new Promise((ok) => server.close(ok)) };
}

/** The Chrome the browser tests drive: SEQ_CHROME, else the usual install on this platform, else null. */
export function chromePath() {
  const usual = {
    darwin: ['/Applications/Google Chrome.app/Contents/MacOS/Google Chrome'],
    win32: ['C:/Program Files/Google/Chrome/Application/chrome.exe', path.join(os.homedir(), 'AppData/Local/Google/Chrome/Application/chrome.exe')],
    linux: ['/usr/bin/google-chrome', '/usr/bin/chromium', '/usr/bin/chromium-browser'],
  };
  const tries = [process.env.SEQ_CHROME, ...(usual[process.platform] ?? [])].filter(Boolean);
  return tries.find((p) => fs.existsSync(p)) ?? null;
}

/** A sentence that shouts. The brand's voice is plain, warm and accountable: no exclamation marks. */
export const shouts = (text) => text.split(/\n+/).filter((line) => line.includes('!'));
