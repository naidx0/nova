import { strict as assert } from "node:assert";
import { createRequire } from "node:module";
import test from "node:test";

test("only a complete room link reaches the renderer, including a cold start", () => {
  const { inbox } = createRequire(import.meta.url)("../room_links.cjs");
  const link = "sequence://join/" + ["AAAA", "BBBB", "CCCC", "DDDD"].join("-");
  const seen: string[] = [];
  const links = inbox(["app", link], () => seen.push("wake"));
  assert.equal(links.take(), link);
  assert.equal(links.take(), undefined);
  for (const bad of [link + "?next=1", link + "/more", " --" + link, link.replace("join", "device"), link.slice(0, -1)]) {
    links.open(bad);
    assert.equal(links.take(), undefined);
  }
  links.open(link);
  assert.deepEqual(seen, ["wake"]);
  assert.equal(links.take(), link);
});

test("a Worker's connect link reaches the renderer as its host, kept across a cold start; anything else is dropped", () => {
  const { connectInbox, parseConnect } = createRequire(import.meta.url)("../room_links.cjs");
  const link = "sequence://connect/Connect-7.Example.workers.dev";
  const seen: string[] = [];
  const links = connectInbox(["app", "sequence://join/AAAA-BBBB-CCCC-DDDD", link], () => seen.push("wake"));
  assert.deepEqual(links.take(), { host: "connect-7.example.workers.dev" });
  assert.equal(links.take(), undefined);
  assert.deepEqual(parseConnect("sequence://connect/localhost:8787/"), { host: "localhost:8787" });
  assert.deepEqual(parseConnect(link + "#tok_EN-1"), { host: "connect-7.example.workers.dev", fragment: "tok_EN-1" });
  for (const bad of [
    "sequence://connect/", "sequence://connect/user@host.test", "sequence://connect/host.test?next=1",
    "sequence://connect/host.test/path", "sequence://connect/host.test:0", "sequence://connect/host.test:65536",
    "sequence://connect/[::1]", "sequence://connect/-host.test", "sequence://connect/host..test",
    "sequence://connect/host.test#a b", "sequence://connect/host.test#a#b", " sequence://connect/host.test",
    "https://host.test", "sequence://join/host.test", "sequence://connect/" + "a".repeat(64) + ".test",
  ]) {
    links.open(bad);
    assert.equal(links.take(), undefined, bad);
  }
  links.open(link);
  assert.deepEqual(seen, ["wake"]);
  assert.deepEqual(links.take(), { host: "connect-7.example.workers.dev" });
});

test("a connect link's host is used only once its /health answers as the Worker, over https unless loopback", async () => {
  const { checkConnect } = createRequire(import.meta.url)("../room_links.cjs");
  // product-copy: begin
  const SERVICE = "nova-connect";
  // product-copy: end
  const asked: Array<{ url: string; init: any }> = [];
  const answer = (status: number, body: unknown) => async (url: string, init: any) => {
    asked.push({ url, init });
    return new Response(JSON.stringify(body), { status });
  };
  const healthy = answer(200, { ok: true, service: SERVICE });
  assert.equal(await checkConnect("connect.example.test", healthy), "https://connect.example.test");
  assert.equal(asked[0].url, "https://connect.example.test/health");
  assert.equal(asked[0].init.redirect, "error", "a redirect to another host is not followed");
  assert.equal(await checkConnect("localhost:8787", healthy), "http://localhost:8787");
  assert.equal(await checkConnect("127.0.0.1:8787", healthy), "http://127.0.0.1:8787");
  await assert.rejects(checkConnect("connect.example.test", answer(200, { ok: true, service: "other" })), /is not a/);
  await assert.rejects(checkConnect("connect.example.test", answer(200, { service: SERVICE })), /is not a/);
  await assert.rejects(checkConnect("connect.example.test", answer(404, { ok: true, service: SERVICE })), /is not a/);
  await assert.rejects(checkConnect("connect.example.test", async () => { throw new Error("offline"); }), /could not reach connect\.example\.test/);
  // It answered, so it was reached: a page that is not JSON is some other site, never a network failure.
  const page = async () => new Response("<!doctype html><title>Parked</title>", { status: 200 });
  await assert.rejects(checkConnect("connect.example.test", page), (e: Error) =>
    /^connect\.example\.test is not a/.test(e.message) && !/could not reach/.test(e.message));
  const before = asked.length;
  // Only a string is a host: undefined, null or a number never becomes "https://undefined/health".
  for (const bad of ["user@connect.example.test", "connect.example.test/x", "connect.example.test#t", "", undefined, null, 8787, ["a.test"]])
    await assert.rejects(checkConnect(bad, healthy), /not a .* address/, String(bad));
  assert.equal(asked.length, before, "a host that is not one is never fetched");
});
