import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { resolveFileRef } from "../src/file_ref";
import { ProjectFiles } from "../src/message";
import Reply, { FileCode, openLink } from "../src/markdown";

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
  // The chip carries its file's format mark before the code's text (links.test.tsx has each format).
  // Tooltips show the destination including its line. Disabled paths stay out of keyboard navigation.
  assert.match(html, /<button type="button" class="fileRef" title="drone-rl-3d\/environment.html" data-mark="code"><code><svg aria-hidden="true" viewBox="0 0 256 256" fill="currentColor" class="chipMark"><path d="[^"]+"><\/path><\/svg>drone-rl-3d\/environment.html<\/code><\/button>/);
  assert.match(html, /<button type="button" class="fileRef" title="src\/app.ts:42" data-mark="code"><code><svg aria-hidden="true" viewBox="0 0 256 256" fill="currentColor" class="chipMark"><path d="[^"]+"><\/path><\/svg>src\/app.ts:42<\/code><\/button>/);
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

// A reply's `[sweep results](results/sweep.md)` went nowhere when clicked: only a web link was followed.
const root = "C:\\dev\\proj";
const clicked = (href: string) => {
  const followed: string[] = [], opened: [string, number | undefined][] = [];
  openLink(href, (url) => followed.push(url), { list: files, root, open: (path, line) => opened.push([path, line]) });
  return { followed, opened };
};

test("a link to a project file opens it in Files: from the folder, encoded, at a line, as a file URL or an absolute path", () => {
  assert.deepEqual(clicked("src/app.ts").opened, [["src/app.ts", undefined]]);
  assert.deepEqual(clicked("./src/main.tsx#L7").opened, [["src/main.tsx", 7]]);
  assert.deepEqual(clicked("src/app.ts:42").opened, [["src/app.ts", 42]]);
  assert.deepEqual(clicked("scene.html").opened, [["drone-rl-3d/scene.html", undefined]]);
  // An ignored file the list leaves out (a run's results) is still the folder's own.
  assert.deepEqual(clicked("results/sweep%20results.md").opened, [["results/sweep results.md", undefined]]);
  assert.deepEqual(clicked("C:/dev/proj/results/sweep.md").opened, [["results/sweep.md", undefined]]);
  assert.deepEqual(clicked("c:\\Dev\\Proj\\src\\app.ts").opened, [["src/app.ts", undefined]]);
  assert.deepEqual(clicked("file:///C:/dev/proj/README.md#L3").opened, [["README.md", 3]]);
  // A worktree's own copy of a listed file, by its absolute path: the listed file it ends with.
  assert.deepEqual(clicked("/home/me/wt/feature/src/app.ts").opened, [["src/app.ts", undefined]]);
  // A query and a fragment other than a line belong to the URL, not the path: the file opens at its top.
  assert.deepEqual(clicked("docs/USING.md#setup").opened, [["docs/USING.md", undefined]]);
  assert.deepEqual(clicked("src/app.ts?raw=1").opened, [["src/app.ts", undefined]]);
  assert.deepEqual(clicked("src/app.ts?plain=1#L4").opened, [["src/app.ts", 4]]);
  assert.deepEqual(clicked("file:///C:/dev/proj/README.md?x#intro").opened, [["README.md", undefined]]);
  // An encoded `#` is part of the name.
  assert.deepEqual(clicked("notes%231.md").opened, [["notes#1.md", undefined]]);
});

test("a link that leaves the project opens nothing, and a web link still goes to the browser", () => {
  for (const href of ["../secret.env", "results/../../secret.env", "C:/dev/proj/../other/x.md", "C:/dev/other/x.md",
    "file:///etc/passwd", "/etc/passwd", "~/notes.md", "#heading", "mailto:me@example.com", "javascript:alert(1)", "",
    "%E0%A4%A", "src//app.ts", "#L12", "?raw=1", "?x#L3"]) {
    const { followed, opened } = clicked(href);
    assert.deepEqual([followed, opened], [[], []], href);
  }
  assert.deepEqual(clicked("https://example.com/x").followed, ["https://example.com/x"]);
  assert.deepEqual(clicked("http://localhost:5173").followed, ["http://localhost:5173"]);
  assert.deepEqual(clicked("https://example.com/x").opened, []);
  // With no project files listed (a page that is not a thread) a file link stays inert.
  const opened: string[] = [];
  openLink("src/app.ts", () => opened.push("followed"), null);
  assert.deepEqual(opened, []);
});

test("a file link keeps its target through Markdown, and any other scheme is still dropped", () => {
  const html = (text: string) => renderToStaticMarkup(<Reply text={text} />);
  assert.match(html("[sweep](C:/dev/proj/results/sweep.md)"), /<a href="C:\/dev\/proj\/results\/sweep.md"/);
  assert.match(html("[readme](file:///C:/dev/proj/README.md)"), /<a href="file:\/\/\/C:\/dev\/proj\/README.md"/);
  assert.match(html("[sweep](<results/sweep results.md>)"), /<a href="results\/sweep%20results.md"/);
  assert.match(html("[x](javascript:alert(1))"), /<a href=""/);
});

test("a Windows path with backslashes keeps its destination and line through Markdown", () => {
  const path = "C:\\dev\\proj\\src\\app.ts";
  const target = path + "#L7";
  const html = renderToStaticMarkup(
    <ProjectFiles.Provider value={{ list: files, root, open() {} }}>
      <Reply text={"[" + target + "](" + target + ")"} />
    </ProjectFiles.Provider>,
  );
  const href = html.match(/<a href="([^"]+)"/)?.[1];
  assert.ok(href, html);
  assert.equal(decodeURIComponent(href), target);
  assert.ok(html.includes('title="' + path + ':7"'), html);
  assert.match(html, /data-mark="code"/);
  assert.equal(html.replace(/<[^>]+>/g, ""), "app.ts:7");
  assert.deepEqual(clicked(href), { followed: [], opened: [["src/app.ts", 7]] });
  assert.match(renderToStaticMarkup(<Reply text={"[x](custom:\\dev\\app.ts#L7)"} />), /<a href=""/);
});
