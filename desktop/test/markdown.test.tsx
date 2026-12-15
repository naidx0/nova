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

test("a unique extensionless or dot file name names its listed file too", () => {
  const listed = [...files, "Dockerfile", "build/Makefile", ".gitignore", "web/.env"];
  assert.deepEqual(resolveFileRef("Dockerfile", listed), { path: "Dockerfile" });
  assert.deepEqual(resolveFileRef("Makefile", listed), { path: "build/Makefile" });
  assert.deepEqual(resolveFileRef("build/Makefile", listed), { path: "build/Makefile" });
  assert.deepEqual(resolveFileRef(".gitignore", listed), { path: ".gitignore" });
  assert.deepEqual(resolveFileRef(".env:2", listed), { path: "web/.env", line: 2 });
  assert.equal(resolveFileRef("Makefile", files), null);
});

test("a URI is never a file, even one the project happens to list", () => {
  const listed = [...files, "file:src/app.ts", "file:1/app.ts", "mailto:app.ts", "mailto:123@example.com", "app.ts", "x+y.z:w"];
  for (const text of ["file:src/app.ts", "file:1/app.ts", "mailto:app.ts", "mailto:123@example.com", "x+y.z:w", "app.ts:", "C:src/app.ts"])
    assert.equal(resolveFileRef(text, listed), null, text);
  // A line after a file name is not a scheme.
  assert.deepEqual(resolveFileRef("app.ts:42", listed), { path: "app.ts", line: 42 });
  assert.deepEqual(resolveFileRef("README.md:3:1", listed), { path: "README.md", line: 3 });
});

test("inline code inside a link stays plain code in the link", () => {
  const project = { list: files, open: () => assert.fail("a link's code opens nothing in Files") };
  const html = renderToStaticMarkup(
    <ProjectFiles.Provider value={project}><Reply text={"See [`app.ts`](https://example.com) and `app.ts`."} /></ProjectFiles.Provider>,
  );
  assert.match(html, /<a href="https:\/\/example.com" title="https:\/\/example.com"><code>app.ts<\/code><\/a>/);
  assert.equal(html.match(/fileRef/g)?.length, 1, "only the bare span is a chip");
});

test("a chip that names a line opens its file at that line, and one without a line opens it at the top", () => {
  const opened: [string, number | undefined][] = [];
  const project = { list: files, open: (path: string, line?: number) => opened.push([path, line]) };
  FileCode({ text: "src/app.ts:42", files: project }).props.onClick();
  FileCode({ text: "src/main.tsx#L7", files: project }).props.onClick();
  FileCode({ text: "README.md", files: project }).props.onClick();
  assert.deepEqual(opened, [["src/app.ts", 42], ["src/main.tsx", 7], ["README.md", undefined]]);
});

test("a line of 0 still names a line: the first, so a chip moves an editor already open further down", () => {
  assert.deepEqual(resolveFileRef("src/app.ts:0", files), { path: "src/app.ts", line: 1 });
  assert.deepEqual(resolveFileRef("src/main.tsx#L0", files), { path: "src/main.tsx", line: 1 });
  assert.deepEqual(resolveFileRef("src/app.ts:0:3", files), { path: "src/app.ts", line: 1 });
});
