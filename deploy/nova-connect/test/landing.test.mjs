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
  assert.doesNotMatch(html, /<script[^>]+src=|<link[^>]+href=|<img|url\(|https?:\/\/(?!" \+)/, "nothing loads from elsewhere");
});

test("only GET / is the page", async () => {
  const post = await worker.fetch(new Request("https://connect.test/", { method: "POST" }), {});
  assert.equal(post.status, 404);
  assert.equal((await worker.fetch(new Request("https://connect.test/index.html"), {})).status, 404);
});
