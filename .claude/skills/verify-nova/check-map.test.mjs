import { execFileSync } from "node:child_process";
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

test("Cargo exposes each test target named by the routing recipes", () => {
  const root = new URL("../../../", base);
  const metadata = JSON.parse(execFileSync("cargo", ["metadata", "--locked", "--no-deps", "--format-version", "1"], {
    cwd: root, encoding: "utf8", windowsHide: true,
  }));
  const targets = new Map(metadata.packages.map((pkg) => [
    pkg.name, pkg.targets.filter((t) => t.kind.includes("test")).map((t) => t.name),
  ]));
  const commands = read("SKILL.md").split("\n").filter((line) => line.startsWith("cargo nextest run "));
  assert.ok(commands.length, "missing Rust routing recipes");
  const errors = [];
  const valid = (pkg, name) => targets.get(pkg)?.includes(name) ?? false;
  for (const line of commands) {
    const pkg = line.match(/ -p (\S+)/)?.[1];
    assert.ok(targets.has(pkg), line);
    assert.match(line, / --no-tests fail\b/);
    const name = line.match(/ --test (\S+)/)?.[1];
    if (name && !valid(pkg, name)) errors.push([pkg, name, targets.get(pkg)]);
  }
  assert.deepEqual(errors, []);
  const [pkg, names] = [...targets].find(([, list]) => list.length > 0);
  assert.ok(valid(pkg, names[0]));
  assert.equal(valid(pkg, names[0] + "_missing"), false);
});
