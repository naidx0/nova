import assert from "node:assert/strict";
import { existsSync, readdirSync, readFileSync } from "node:fs";
import { test } from "node:test";

const base = new URL("./", import.meta.url);
const read = (file) => readFileSync(new URL(file, base), "utf8");
const links = (body) => Array.from(body.matchAll(/\]\(\.\/([^/)]+\.md)\)/g), (m) => m[1]).sort();
const features = readdirSync(new URL("features/", base)).filter((f) => f.endsWith(".md") && f !== "README.md").sort();

test("the index links every feature exactly once", () => {
  const index = read("features/README.md");
  assert.deepEqual(links(index), features);
  assert.notDeepEqual(links(index + "\n[duplicate](./" + features[0] + ")"), features);
});

test("the active recipes only point at files in this checkout", () => {
  const commands = ["SKILL.md", "features/README.md", ...features.map((f) => "features/" + f)];
  const root = new URL("../../../", base);
  const missing = (body) => Array.from(body.matchAll(/(?:node |--test |\x60)((?:native|scripts|desktop|crates|\.claude)\/[\w./-]+\.(?:mjs|tsx|rs|toml))\b/g),
    (m) => m[1]).filter((path) => !existsSync(new URL(path, root)));
  assert.deepEqual(missing("node scripts/desktop-check.mjs"), []);
  assert.deepEqual(missing("node scripts/missing-runner.mjs"), ["scripts/missing-runner.mjs"]);
  for (const file of commands) {
    const body = read(file);
    assert.deepEqual(missing(body), [], file);
    assert.doesNotMatch(body, /verify-nova\.mjs (?:build|run|launch|pair|doctor)\b/, file);
  }
});
