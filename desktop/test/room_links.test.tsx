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
