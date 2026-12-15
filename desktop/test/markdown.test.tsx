import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { resolveFileRef } from "../src/file_ref";
import { ProjectFiles } from "../src/message";
import Reply, { FileCode } from "../src/markdown";

const files = [
  "drone-rl-3d/environment.html",
  "drone-rl-3d/scene.html",
  "src/app.ts",
  "src/main.tsx",
  "web/index.ts",
  "api/index.ts",
  "README.md",
];

test("inline code names a project file by its exact path, with ./ and a line kept apart", () => {
  assert.deepEqual(resolveFileRef("drone-rl-3d/environment.html", files), { path: "drone-rl-3d/environment.html" });
  assert.deepEqual(resolveFileRef("./src/app.ts", files), { path: "src/app.ts" });
  assert.deepEqual(resolveFileRef("src/app.ts:42", files), { path: "src/app.ts", line: 42 });
  assert.deepEqual(resolveFileRef("src/app.ts:42:7", files), { path: "src/app.ts", line: 42 });
  assert.deepEqual(resolveFileRef("src/main.tsx#L42", files), { path: "src/main.tsx", line: 42 });
  assert.deepEqual(resolveFileRef("src\\app.ts", files), { path: "src/app.ts" });
  assert.deepEqual(resolveFileRef("README.md", files), { path: "README.md" });
});

test("a bare file name or a path's tail names the one listed file that ends with it", () => {
  assert.deepEqual(resolveFileRef("scene.html", files), { path: "drone-rl-3d/scene.html" });
  assert.deepEqual(resolveFileRef("scene.html:3", files), { path: "drone-rl-3d/scene.html", line: 3 });
  assert.deepEqual(resolveFileRef("app.ts", files), { path: "src/app.ts" });
  // Two index.ts: the name alone names neither, and a folder picks one.
  assert.equal(resolveFileRef("index.ts", files), null);
  assert.deepEqual(resolveFileRef("web/index.ts", files), { path: "web/index.ts" });
  assert.deepEqual(resolveFileRef("api/index.ts:9", files), { path: "api/index.ts", line: 9 });
  // A tail matches whole folders only, and case counts.
  assert.equal(resolveFileRef("rl-3d/scene.html", files), null);
  assert.equal(resolveFileRef("Scene.html", files), null);
});

test("code that names no listed file stays plain: missing files, words, folders and anything outside the project", () => {
  for (const text of ["package.json", "pyproject.toml", "Makefile", "src", "src/", "main", "npm test",
    "../secret.env", "src/../src/app.ts", "./../app.ts", "/src/app.ts", "/etc/passwd", "C:/src/app.ts",
    "~/src/app.ts", "https://x.dev/src/app.ts", "src//app.ts", "", " "])
    assert.equal(resolveFileRef(text, files), null, text);
  assert.equal(resolveFileRef("scene.html", []), null);
});

test("a file chip opens its file in Files, and code with no project files stays plain code", () => {
  const opened: string[] = [];
  const project = { list: files, open: (path: string) => opened.push(path) };
  const chip = FileCode({ text: "scene.html", files: project });
  assert.equal(chip.type, "button");
  chip.props.onClick();
  assert.deepEqual(opened, ["drone-rl-3d/scene.html"]);
  assert.equal(FileCode({ text: "Makefile", files: project }).type, "code");

  const text = "Open `drone-rl-3d/environment.html`, see `src/app.ts:42`, with no `package.json`.\n\n```\nsrc/app.ts\n```";
  const html = renderToStaticMarkup(<ProjectFiles.Provider value={project}><Reply text={text} /></ProjectFiles.Provider>);
  assert.match(html, /<button type="button" class="fileRef" title="Open drone-rl-3d\/environment.html"><code>drone-rl-3d\/environment.html<\/code><\/button>/);
  assert.match(html, /<button type="button" class="fileRef" title="Open src\/app.ts"><code>src\/app.ts:42<\/code><\/button>/);
  assert.match(html, /no <code>package.json<\/code>/);
  // A fenced block is code to read, never a chip.
  assert.match(html, /<pre><code>src\/app.ts\n<\/code><\/pre>/);
  assert.equal(html.match(/fileRef/g)?.length, 2);
  // Without a project's files every span is plain code.
  assert.doesNotMatch(renderToStaticMarkup(<Reply text={text} />), /fileRef/);
});
