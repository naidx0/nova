// Links in a reply drawn by what they name: a GitHub pull request or issue, a project file by its format, a folder, a
// file that leaves the project, and a web link whose words name another host than the one it opens.
import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import { linkFace, formatOf } from "../src/link_face";
import { ProjectFiles } from "../src/message";
import Reply, { copyWritten, FileCode } from "../src/markdown";

const files = [
  "README.md",
  "src/app.ts",
  "src/main.tsx",
  "drone-rl-3d/scene.html",
  "results/2026-12-18T11-38-10.md",
  "results/sweep results.md",
  "docs/plan.pdf",
  "data/sales.csv",
  "data/report.json",
  "shots/home.png",
  "notes/analysis.ipynb",
  "media/intro.mp4",
  "media/theme.mp3",
  "Makefile",
];
const project = { list: files, root: "C:\\dev\\proj", open: () => {} };
const same = (href: string) => linkFace(href, href, project);

test("a GitHub pull request, issue, commit or repository written as its address reads as its short name", () => {
  const pr = "https://github.com/acme/rocket/pull/480";
  assert.deepEqual(same(pr), { mark: "github", label: "PR #480", title: pr });
  assert.deepEqual(same("https://github.com/acme/rocket/issues/12"),
    { mark: "github", label: "Issue #12", title: "https://github.com/acme/rocket/issues/12" });
  assert.equal(same("https://github.com/acme/rocket/pull/480/files")?.label, "PR #480");
  assert.equal(same("https://github.com/acme/rocket/pull/480#issuecomment-9")?.label, "PR #480");
  assert.equal(same("https://www.github.com/acme/rocket/pull/7")?.label, "PR #7");
  assert.equal(same("https://github.com/acme/rocket/commit/abcdef1234567890")?.label, "abcdef1");
  assert.equal(same("https://github.com/acme/rocket")?.label, "acme/rocket");
  // Any other GitHub page keeps its words and still carries the mark.
  assert.deepEqual(same("https://github.com/acme/rocket/actions/runs/1"),
    { mark: "github", title: "https://github.com/acme/rocket/actions/runs/1" });
  // A GFM autolink of a bare www address, and words the reply chose, keep their own text.
  assert.equal(linkFace("http://www.github.com/acme/rocket/pull/3", "www.github.com/acme/rocket/pull/3", null)?.label, "PR #3");
  assert.deepEqual(linkFace(pr, "the fix", null), { mark: "github", title: pr });
});

test("only github.com itself wears the GitHub mark: a look-alike, a sub-path or a sign-in name before it does not", () => {
  for (const href of ["https://github.com.evil.example/acme/rocket/pull/1", "https://evil.example/github.com/acme/rocket/pull/1",
    "https://notgithub.com/acme/rocket/pull/1", "https://gist.github.com/acme/1"])
    assert.notEqual(same(href)?.mark, "github", href);
  // A name and @ before the host hide where the link goes: the real host shows beside it.
  assert.deepEqual(same("https://github.com@evil.example/acme/rocket/pull/1"),
    { title: "https://github.com@evil.example/acme/rocket/pull/1", host: "evil.example" });
  // A host spelled with look-alike letters shows as the address the browser opens.
  const cyrillic = "https://g\u0456thub.com/acme/rocket/pull/1";
  const face = linkFace(cyrillic, cyrillic, null);
  assert.equal(face?.mark, undefined);
  assert.match(face?.host ?? "", /^xn--/);
});

test("a web link whose words name another host shows the host it opens", () => {
  assert.equal(linkFace("https://evil.example/login", "https://github.com/acme/rocket", null)?.host, "evil.example");
  assert.equal(linkFace("https://evil.example/", "www.bank.com", null)?.host, "evil.example");
  assert.equal(linkFace("https://evil.example/", "bank.com/login", null)?.host, "evil.example");
  assert.equal(linkFace("https://evil.example/", "paypal.com", null)?.host, "evil.example");
  // A GitHub link the words disguise keeps the mark and names its host too.
  assert.equal(linkFace("https://github.com/acme/rocket/pull/1", "gitlab.com/acme/rocket", null)?.host, "github.com");
  // Words that name the same host, or no host, or a file name, are honest.
  for (const [href, text] of [["https://docs.example.com/setup", "docs.example.com/setup"],
    ["https://www.example.com/", "example.com"], ["https://evil.example/", "the docs"],
    ["https://example.com/readme", "README.md"], ["https://example.com/app", "app.ts"], ["http://localhost:5173", "http://localhost:5173"]])
    assert.equal(linkFace(href, text, null), null, text);
});

test("a project file link wears its format's mark, and a link written as its own path reads as the file's name", () => {
  assert.deepEqual(same("results/2026-12-18T11-38-10.md"),
    { mark: "markdown", label: "2026-12-18T11-38-10.md", title: "results/2026-12-18T11-38-10.md" });
  assert.deepEqual(same("src/app.ts:42"), { mark: "code", label: "app.ts:42", title: "src/app.ts:42" });
  assert.deepEqual(same("src/main.tsx#L7"), { mark: "code", label: "main.tsx:7", title: "src/main.tsx:7" });
  // A bare name the project lists once: its full path on hover.
  assert.deepEqual(same("scene.html"), { mark: "code", label: "scene.html", title: "drone-rl-3d/scene.html" });
  // Absolute on Windows, as a file URL and on macOS.
  assert.deepEqual(same("C:/dev/proj/README.md"), { mark: "markdown", label: "README.md", title: "C:/dev/proj/README.md" });
  assert.deepEqual(same("file:///C:/dev/proj/docs/plan.pdf"), { mark: "pdf", label: "plan.pdf", title: "C:/dev/proj/docs/plan.pdf" });
  assert.deepEqual(same("/Users/sam/wt/feature/data/sales.csv"),
    { mark: "table", label: "sales.csv", title: "/Users/sam/wt/feature/data/sales.csv" });
  assert.deepEqual(same("results/sweep%20results.md"),
    { mark: "markdown", label: "sweep results.md", title: "results/sweep results.md" });
  // Words the reply chose stay; the mark still says what opens.
  assert.deepEqual(linkFace("results/sweep%20results.md", "the sweep", project),
    { mark: "markdown", title: "results/sweep results.md" });
});

test("each format has its own mark, and a name with no known format is a plain file", () => {
  const marks = Object.fromEntries(["README.md", "a.markdown", "src/app.ts", "lib.rs", "x.py", "page.html", "shots/home.png",
    "logo.svg", "docs/plan.pdf", "data/sales.csv", "t.tsv", "data/report.json", "log.jsonl", "notes/analysis.ipynb",
    "media/intro.mp4", "media/theme.mp3", "Makefile", ".env", "notes.txt", "archive.zip"].map((p) => [p, formatOf(p)]));
  assert.deepEqual(marks, {
    "README.md": "markdown", "a.markdown": "markdown", "src/app.ts": "code", "lib.rs": "code", "x.py": "code",
    "page.html": "code", "shots/home.png": "image", "logo.svg": "image", "docs/plan.pdf": "pdf", "data/sales.csv": "table",
    "t.tsv": "table", "data/report.json": "json", "log.jsonl": "json", "notes/analysis.ipynb": "notebook",
    "media/intro.mp4": "video", "media/theme.mp3": "audio", "Makefile": "file", ".env": "file", "notes.txt": "file",
    "archive.zip": "file",
  });
});

test("a folder of the project wears the folder mark, with or without its closing slash", () => {
  assert.deepEqual(same("drone-rl-3d"), { mark: "folder", label: "drone-rl-3d", title: "drone-rl-3d" });
  assert.deepEqual(same("drone-rl-3d/"), { mark: "folder", label: "drone-rl-3d", title: "drone-rl-3d/" });
  assert.deepEqual(same("C:/dev/proj/src/"), { mark: "folder", label: "src", title: "C:/dev/proj/src/" });
  // A trailing slash names a folder even where no list says what is in it.
  assert.deepEqual(linkFace("build/", "build/", null), { mark: "folder", label: "build", title: "build/" });
});

test("a file link that leaves the project says so, and with no project to check against it is only a file", () => {
  assert.deepEqual(same("../secret.env"), { mark: "file", label: "secret.env", title: "../secret.env", missing: true });
  assert.deepEqual(same("/etc/passwd"), { mark: "file", label: "passwd", title: "/etc/passwd", missing: true });
  assert.deepEqual(same("C:/dev/other/notes.md"), { mark: "markdown", label: "notes.md", title: "C:/dev/other/notes.md", missing: true });
  assert.deepEqual(linkFace("../secret.env", "../secret.env", null), { mark: "file", label: "secret.env", title: "../secret.env" });
});

test("an anchor, a query, another scheme or nothing is no file", () => {
  for (const href of ["#setup", "?raw=1", "mailto:me@example.com", "tel:123", "", "javascript:alert(1)"])
    assert.equal(linkFace(href, href, project), null, href);
});

const html = (text: string, list: typeof project | null = project) =>
  renderToStaticMarkup(<ProjectFiles.Provider value={list}><Reply text={text} /></ProjectFiles.Provider>);

test("a reply draws the mark before the label and keeps the address it was written with for copying", () => {
  const out = html("PR https://github.com/acme/rocket/pull/480 has zero failed checks.");
  assert.match(out, /<a href="https:\/\/github.com\/acme\/rocket\/pull\/480" title="https:\/\/github.com\/acme\/rocket\/pull\/480" class="mdLink" data-mark="github" data-copy="https:\/\/github.com\/acme\/rocket\/pull\/480"><span class="mdHead"><svg[^>]*aria-hidden="true"[^>]*>.*?<\/svg>P<\/span>R #480<\/a>/);
  const file = html("The checks [results/2026-12-18T11-38-10.md](results/2026-12-18T11-38-10.md) passed.");
  assert.match(file, /<a href="results\/2026-12-18T11-38-10.md" title="results\/2026-12-18T11-38-10.md" class="mdLink" data-mark="markdown" data-copy="results\/2026-12-18T11-38-10.md"><span class="mdHead"><svg[^>]*>.*?<\/svg>2<\/span>026-12-18T11-38-10.md<\/a>/);
  // Words the reply chose are drawn as written, with nothing to swap back when copied.
  const chosen = html("See [the sweep](results/sweep.md).");
  assert.match(chosen, /<a href="results\/sweep.md" title="results\/sweep.md" class="mdLink" data-mark="markdown"><span class="mdHead"><svg[^>]*>.*?<\/svg>t<\/span>he sweep<\/a>/);
  // Code in a link stays plain code behind the mark.
  assert.match(html("Open [`app.ts`](src/app.ts)."), /data-mark="code"><svg[^>]*>.*?<\/svg><code>app.ts<\/code><\/a>/);
});

test("a disguised link shows its real host inside the link, and a link out of the project is marked unavailable", () => {
  assert.match(html("Sign in at [https://github.com/acme](https://evil.example/login)."),
    /<a href="https:\/\/evil.example\/login" title="https:\/\/evil.example\/login" class="mdLink">https:\/\/github.com\/acme<span class="linkHost">evil.example<\/span><\/a>/);
  assert.match(html("Read [../secret.env](../secret.env)."),
  // Tooltips show the destination including its line. Disabled paths stay out of keyboard navigation.
    /<a href="..\/secret.env" title="..\/secret.env" class="mdLink" data-mark="file" aria-disabled="true" data-copy="..\/secret.env" tabindex="-1">/);
});

test("formatting cannot hide the actual destination or turn folders into file actions", () => {
  for (const words of ["`https://github.com/acme`", "**paypal.com**", "git**hub**.com"]) {
    assert.match(html("[" + words + "](https://evil.example/login)"), /<span class="linkHost">evil.example<\/span>/);
  }
  assert.doesNotMatch(html("[**github.com**](https://github.com/acme)"), /linkHost/);
  assert.match(html("[**github.com**](https://github.com/acme)"), /<strong>github.com<\/strong>/);
  for (const folder of ["drone-rl-3d", "drone-rl-3d/"]) {
    assert.match(html("[folder](" + folder + ")"), /data-mark="folder" aria-disabled="true"/);
  }
});

test("hover and focus reveal one exact destination until Escape, scrolling or unmount", () => {
  const { JSDOM } = createRequire(import.meta.url)("jsdom");
  const { window } = new JSDOM("<article></article>");
  const doc = window.document;
  const chip = FileCode({ text: "src/app.ts:42", files: { list: files, open() {} } });
  doc.querySelector("article").innerHTML = renderToStaticMarkup(chip);
  const button = doc.querySelector("button");
  const dispose = chip.props.ref(button);
  const tip = () => doc.querySelector('[role="tooltip"]');
  assert.equal(tip(), null);
  button.dispatchEvent(new window.MouseEvent("mouseenter"));
  assert.equal(tip().textContent, "src/app.ts:42");
  assert.equal(button.getAttribute("aria-describedby"), tip().id);
  assert.equal(button.hasAttribute("title"), false);
  window.dispatchEvent(new window.KeyboardEvent("keydown", { key: "Escape" }));
  assert.equal(tip(), null);
  button.focus();
  assert.equal(tip().textContent, "src/app.ts:42");
  doc.dispatchEvent(new window.Event("scroll"));
  assert.equal(tip(), null);
  button.dispatchEvent(new window.MouseEvent("mouseenter"));
  dispose();
  assert.equal(tip(), null);
  assert.equal(button.title, "src/app.ts:42");
  window.close();
});

test("commands and addresses in code stay code, never links", () => {
  const out = html("Run `gh pr view https://github.com/acme/rocket/pull/480` or `open README.md --app x`.\n\n```sh\ncurl https://github.com/acme/rocket/pull/480\ncat README.md\n```");
  assert.doesNotMatch(out, /<a /);
  assert.doesNotMatch(out, /data-mark/);
  assert.match(out, /<code>gh pr view https:\/\/github.com\/acme\/rocket\/pull\/480<\/code>/);
});

test("a plain web link is drawn as before", () => {
  assert.match(html("Docs at https://example.com/docs and [the guide](https://example.com/guide)."),
    /<a href="https:\/\/example.com\/docs" title="https:\/\/example.com\/docs">https:\/\/example.com\/docs<\/a> and <a href="https:\/\/example.com\/guide" title="https:\/\/example.com\/guide">the guide<\/a>/);
});

test("an inline file chip wears its file's mark inside the chip", () => {
  const out = html("Edit `src/app.ts:42` and `README.md`, not `npm test`.");
  assert.match(out, /<button type="button" class="fileRef" title="src\/app.ts:42" data-mark="code"><code><svg[^>]*class="chipMark"[^>]*>.*?<\/svg>src\/app.ts:42<\/code><\/button>/);
  assert.match(out, /<button type="button" class="fileRef" title="README.md" data-mark="markdown"><code><svg[^>]*class="chipMark"[^>]*>.*?<\/svg>README.md<\/code><\/button>/);
  assert.match(out, /not <code>npm test<\/code>/);
});

test("copying a reply gives back the addresses its short labels stand for, and leaves other copies alone", () => {
  const { JSDOM } = createRequire(import.meta.url)("jsdom");
  const dom = new JSDOM("<article></article>");
  const doc = dom.window.document;
  const article = doc.querySelector("article")!;
  article.innerHTML = html("PR https://github.com/acme/rocket/pull/480 has [the sweep](results/sweep.md) attached.");
  const copy = () => {
    const data: Record<string, string> = {};
    let stopped = false;
    copyWritten({
      currentTarget: article as unknown as HTMLElement,
      clipboardData: { setData: (type: string, value: string) => { data[type] = value; } } as unknown as DataTransfer,
      preventDefault: () => { stopped = true; },
    });
    return { data, stopped };
  };
  const range = doc.createRange();
  range.selectNodeContents(article.querySelector("p")!);
  doc.getSelection()!.removeAllRanges();
  doc.getSelection()!.addRange(range);
  const whole = copy();
  assert.equal(whole.stopped, true);
  assert.equal(whole.data["text/plain"], "PR https://github.com/acme/rocket/pull/480 has the sweep attached.");
  // Rich text keeps the label on its link, without the mark.
  assert.match(whole.data["text/html"], /^PR <a href="https:\/\/github.com\/acme\/rocket\/pull\/480"[^>]*><span class="mdHead">P<\/span>R #480<\/a> has /);
  assert.doesNotMatch(whole.data["text/html"], /<svg/);
  // A selection with no short label copies as the browser would.
  range.selectNodeContents(article.querySelector('a[data-mark="markdown"]')!);
  doc.getSelection()!.removeAllRanges();
  doc.getSelection()!.addRange(range);
  assert.deepEqual(copy(), { data: {}, stopped: false });
  doc.getSelection()!.removeAllRanges();
  assert.deepEqual(copy(), { data: {}, stopped: false });
  article.innerHTML = html("See [github.com](https://evil.example/) and https://github.com/acme/rocket/pull/480");
  range.selectNodeContents(article.querySelector("p")!);
  doc.getSelection()!.addRange(range);
  const mixed = copy().data;
  assert.equal(mixed["text/plain"], "See github.com and https://github.com/acme/rocket/pull/480");
  assert.doesNotMatch(mixed["text/html"], /linkHost/);
});
