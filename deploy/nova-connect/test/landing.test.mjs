// GET /: the page Deploy to Cloudflare leaves a person on, with one link that hands this Worker to the app.
import { test } from "node:test";
import assert from "node:assert/strict";
import worker from "../src/index.js";

test("GET / is a self-contained page whose one button opens sequence://connect/<host>", async () => {
  const res = await worker.fetch(new Request("https://connect-7.example.workers.dev/"), {});
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("content-type"), "text/html; charset=utf-8");
  assert.equal(res.headers.get("referrer-policy"), "no-referrer");
  assert.equal(res.headers.get("cache-control"), "no-store");
  assert.match(res.headers.get("content-security-policy"), /default-src 'none'/);
  const html = await res.text();
  assert.match(html, /<a class="open" href="sequence:\/\/connect\/connect-7\.example\.workers\.dev">Open in Nova<\/a>/);
  assert.match(html, /Copy address/);
  assert.doesNotMatch(html, /<script[^>]+src=|<link[^>]+href=|<img|url\(|https?:\/\//, "nothing loads from elsewhere");
});

test("Copy address copies the page's own origin, so a local http dev server copies its real address", async () => {
  const html = await (await worker.fetch(new Request("http://localhost:8787/"), {})).text();
  assert.match(html, /<p id="host">localhost:8787<\/p>/);
  assert.match(html, /navigator\.clipboard\.writeText\(location\.origin\)/);
  assert.doesNotMatch(html, /"https:\/\/" \+/, "the scheme is never assumed");
});

test("a hostile host is escaped everywhere the page shows it, and the page is never sniffed or framed", async () => {
  // The URL parser lets ", ' and & through into a host; the page must not let them out of its markup.
  const res = await worker.fetch(new Request(`https://a"b&c'd.test/`), {});
  const html = await res.text();
  assert.equal(new URL(`https://a"b&c'd.test/`).host, `a"b&c'd.test`, "control: the host carries them");
  assert.match(html, /<p id="host">a&#34;b&#38;c&#39;d\.test<\/p>/);
  assert.match(html, /href="sequence:\/\/connect\/a&#34;b&#38;c&#39;d\.test">/);
  assert.doesNotMatch(html, /a"b|b&c|c'd/, "no raw character reaches the markup");
  assert.equal(res.headers.get("x-content-type-options"), "nosniff");
  assert.match(res.headers.get("content-security-policy"), /(^|; )frame-ancestors 'none'(;|$)/);
});

test("only GET / is the page", async () => {
  const post = await worker.fetch(new Request("https://connect.test/", { method: "POST" }), {});
  assert.equal(post.status, 404);
  assert.equal((await worker.fetch(new Request("https://connect.test/index.html"), {})).status, 404);
});
