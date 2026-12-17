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
  // Every computer of the person joins this one Worker: the page says so, so nobody deploys a second one for a laptop.
  assert.match(html, /<p class="note">On your other computers, open this page and click Open in Nova there too\.<\/p>/);
  assert.doesNotMatch(html, /[Dd]eploy/, "the page never sends anyone to deploy again");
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

// GET /add: where an Add a device link (https://<host>/add#<invite>) opens on the new computer.
const INVITE = "q4Lw-Vb8_xN2cT0aRk7mJe";

/** Runs the page's own inline script against a page whose address is `href`: what it shows, links and copies. */
async function run(html, href) {
  const script = /<script>([\s\S]*)<\/script>/.exec(html)[1];
  const el = (id) => ({ id, hidden: /\bid="(invite|incomplete)"[^>]*\bhidden\b/.test(html) && id === "invite",
    href: id === "open" ? "#" : undefined, textContent: "", onclick: null });
  const els = Object.fromEntries(["invite", "open", "copy", "incomplete"].map((id) => [id, el(id)]));
  const copied = [];
  const u = new URL(href);
  const context = {
    location: { hash: u.hash, host: u.host, href: u.href, origin: u.origin },
    document: { getElementById: (id) => els[id] },
    navigator: { clipboard: { writeText: async (t) => { copied.push(t); } } },
  };
  (await import("node:vm")).runInNewContext(script, context);
  if (els.copy.onclick) await els.copy.onclick({ target: els.copy });
  return { els, copied };
}

test("GET /add is a self-contained page with the same strict headers as GET /", async () => {
  const res = await worker.fetch(new Request("https://connect-7.example.workers.dev/add"), {});
  assert.equal(res.status, 200);
  assert.equal(res.headers.get("content-type"), "text/html; charset=utf-8");
  assert.equal(res.headers.get("referrer-policy"), "no-referrer");
  assert.equal(res.headers.get("cache-control"), "no-store");
  assert.equal(res.headers.get("x-content-type-options"), "nosniff");
  const csp = res.headers.get("content-security-policy");
  for (const rule of ["default-src 'none'", "base-uri 'none'", "form-action 'none'", "frame-ancestors 'none'"])
    assert.match(csp, new RegExp(`(^|; )${rule}(;|$)`), rule);
  const html = await res.text();
  assert.match(html, /<p id="host">connect-7\.example\.workers\.dev<\/p>/);
  assert.match(html, />Open in Nova<\/a>/);
  assert.match(html, />Copy link<\/button>/);
  assert.doesNotMatch(html, /<script[^>]+src=|<link[^>]+href=|<img|url\(|https?:\/\//, "nothing loads from elsewhere");
});

test("the invite never reaches the server: the page is the same whatever the link carries", async () => {
  // A browser never sends the fragment; a query a hand-made link might carry is not read either.
  const bare = await (await worker.fetch(new Request("https://connect.test/add"), {})).text();
  const asked = await (await worker.fetch(new Request(`https://connect.test/add?i=${INVITE}#${INVITE}`), {})).text();
  assert.equal(asked, bare);
  assert.doesNotMatch(bare, new RegExp(INVITE));
});

test("with an invite in the fragment, Open in Nova hands it to the app and Copy link copies the whole link", async () => {
  const html = await (await worker.fetch(new Request("https://connect-7.example.workers.dev/add"), {})).text();
  const link = `https://connect-7.example.workers.dev/add#${INVITE}`;
  const { els, copied } = await run(html, link);
  assert.equal(els.open.href, `sequence://connect/connect-7.example.workers.dev#${INVITE}`);
  assert.equal(els.invite.hidden, false, "the buttons show");
  assert.equal(els.incomplete.hidden, true, "the incomplete note goes");
  assert.deepEqual(copied, [link], "the link as pasted into Join in the app");
  assert.equal(els.copy.textContent, "Copied");
  // A query a messaging app adds to the link is not copied: Join reads `<server>/add#<invite>`.
  const tagged = await run(html, `https://connect-7.example.workers.dev/add?utm_source=chat#${INVITE}`);
  assert.deepEqual(tagged.copied, [link]);
  assert.equal(tagged.els.open.href, `sequence://connect/connect-7.example.workers.dev#${INVITE}`);
  // A local `wrangler dev` keeps its port, and copies its own http address.
  const local = await run(await (await worker.fetch(new Request("http://localhost:8787/add"), {})).text(),
    `http://localhost:8787/add#${INVITE}`);
  assert.equal(local.els.open.href, `sequence://connect/localhost:8787#${INVITE}`);
  assert.deepEqual(local.copied, [`http://localhost:8787/add#${INVITE}`]);
});

test("a link with no invite, or one that is not an invite, says so and offers nothing to open", async () => {
  const html = await (await worker.fetch(new Request("https://connect.test/add"), {})).text();
  // Before any script runs the page already says it is incomplete, and its buttons are hidden.
  assert.match(html, /<div id="invite" hidden>/);
  assert.match(html, /<p id="incomplete">This invite link is incomplete\. Open Add a device in Nova to make a new one\.<\/p>/);
  for (const hash of ["", "#", "#short", `#${INVITE}"><b>`, `#${"a".repeat(65)}`, `#${INVITE}/x`, `#${INVITE}%20`]) {
    const { els, copied } = await run(html, "https://connect.test/add" + hash);
    assert.equal(els.open.href, "#", hash);
    assert.equal(els.invite.hidden, true, hash);
    assert.equal(els.incomplete.hidden, false, hash);
    assert.deepEqual(copied, [], hash);
  }
  // Control: the shortest and longest invites the page takes.
  for (const token of ["a".repeat(16), "Z_-9".repeat(16)])
    assert.equal((await run(html, `https://connect.test/add#${token}`)).els.invite.hidden, false, token);
});

test("a hostile host is escaped on GET /add too, and the script builds the app link from the page's own address", async () => {
  const html = await (await worker.fetch(new Request(`https://a"b&c'd.test/add`), {})).text();
  assert.match(html, /<p id="host">a&#34;b&#38;c&#39;d\.test<\/p>/);
  assert.doesNotMatch(html, /a"b|b&c|c'd/, "no raw character reaches the markup");
  assert.match(html, /"sequence:\/\/connect\/" \+ location\.host \+ "#" \+ token/);
});

test("only GET /add is the invite page", async () => {
  assert.equal((await worker.fetch(new Request("https://connect.test/add", { method: "POST" }), {})).status, 404);
  assert.equal((await worker.fetch(new Request("https://connect.test/add/"), {})).status, 404);
  assert.equal((await worker.fetch(new Request("https://connect.test/add.html"), {})).status, 404);
});
