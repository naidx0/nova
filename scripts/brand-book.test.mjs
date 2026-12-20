// The brand book (docs/brand/v2/book/index.html) is built from tokens.json, bots.json, icons.tsx, the mark and the
// homepage wordmark. Rebuild it into a temporary file: it must equal the committed page, so a token change that skips
// the rebuild fails here instead of leaving the book out of date.
import { test } from "node:test";
import assert from "node:assert/strict";
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, realpathSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const root = resolve(import.meta.dirname, "..");
const book = join(root, "docs/brand/v2/book");

test("the committed brand book is what build.mjs makes from today's tokens", () => {
  const dir = realpathSync(mkdtempSync(join(tmpdir(), "brand-book-")));
  try {
    const out = join(dir, "index.html");
    execFileSync(process.execPath, [join(book, "build.mjs"), "--out", out], { stdio: "pipe", windowsHide: true });
    const fresh = readFileSync(out, "utf8");
    const committed = readFileSync(join(book, "index.html"), "utf8");
    assert.ok(fresh === committed, "docs/brand/v2/book/index.html is stale: run node docs/brand/v2/book/build.mjs");
  } finally {
    rmSync(dir, { recursive: true, force: true });
  }
});

test("the book quotes the accent and the ground straight from tokens.json", () => {
  const tokens = JSON.parse(readFileSync(join(root, "docs/brand/v2/tokens.json"), "utf8"));
  const html = readFileSync(join(book, "index.html"), "utf8");
  for (const t of ["--plan", "--bg", "--t1", "--add-text", "--del-text"]) {
    assert.ok(html.includes(tokens.light[t]), `the book does not show ${t} light ${tokens.light[t]}`);
    assert.ok(html.includes(tokens.dark[t]), `the book does not show ${t} dark ${tokens.dark[t]}`);
  }
});
