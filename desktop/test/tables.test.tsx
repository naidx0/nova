import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";
import { ProjectFiles } from "../src/message";
import Reply from "../src/markdown";

const decisions = "## Design decisions\n\n| Area | Choice |\n|---|---|\n| Layout | Side by side |\n| Tables | Hairline rows |\n";
const measurements = "## Measurements\n\n| Metric | Before | After |\n|---|--:|--:|\n| Column | 744 px | 744 px |\n| Grid | 2 lines | 1 line |\n";
const draw = (text: string, streaming = false, inline = false) =>
  renderToStaticMarkup(<Reply text={text} streaming={streaming} inline={inline} />);
const groups = (html: string) => html.match(/<div class="mdTables"[^>]*>/g) ?? [];

test("two short tables under sibling headings share one adaptive row, each with its own heading", () => {
  for (const inline of [false, true]) {
    const html = draw("Here is what changed.\n\n" + decisions + "\n" + measurements + "\nBoth hold at every width.", false, inline);
    assert.equal(groups(html).length, 1, html);
    // The row knows the width each table reads well at, so the stylesheet can stack them when the reply is narrower.
    assert.match(groups(html)[0] ?? "", /style="--tables-min:\d+ch"/);
    const row = /<div class="mdTables"[^>]*>(.*?)<\/div>/s.exec(html)![1];
    const sections = row.match(/<section>.*?<\/section>/gs)!;
    assert.equal(sections.length, 2);
    assert.match(sections[0], /^<section><h2>Design decisions<\/h2>\s*<table>/);
    assert.match(sections[1], /^<section><h2>Measurements<\/h2>\s*<table>/);
    // The prose around the row stays outside it, in reading order.
    assert.ok(html.indexOf("Here is what changed.") < html.indexOf("mdTables"));
    assert.ok(html.indexOf("Both hold at every width.") > html.lastIndexOf("</section>"));
  }
});

test("a heading written right on top of its table is the same unit as one a blank line apart", () => {
  const html = draw(decisions.replace("\n\n", "\n") + "\n" + measurements);
  assert.equal(groups(html).length, 1, html);
  assert.equal(html.match(/<section>/g)?.length, 2);
});

test("tables keep their Markdown inside the row: alignment, links, code chips and emphasis", () => {
  const files = { list: ["src/app.ts"], open() {} };
  const text = "### Plan\n\n| File | Note |\n|---|:-:|\n| `src/app.ts` | **kept** |\n\n### Links\n\n| Name | Where |\n|---|---|\n| Docs | [guide](https://example.com/guide) |\n";
  const html = renderToStaticMarkup(<ProjectFiles.Provider value={files}><Reply text={text} /></ProjectFiles.Provider>);
  assert.equal(groups(html).length, 1, html);
  assert.match(html, /<th style="text-align:center">Note<\/th>/);
  assert.match(html, /class="fileRef"[^>]*title="src\/app.ts"/);
  assert.match(html, /<strong>kept<\/strong>/);
  assert.match(html, /<a href="https:\/\/example.com\/guide"[^>]*>guide/);
});

for (const [kind, value] of [["paragraph", "These notes explain the design in detail. ".repeat(6)], ["long identifier", "a".repeat(500)]]) {
  test("a " + kind + " keeps even a two-column table out of a row", () => {
    const html = draw(decisions + "\n" + decisions.replace("Side by side", value));
    assert.equal(html.match(/<table>/g)?.length, 2);
    assert.equal(groups(html).length, 0, html);
  });
}

test("everything else stays one column: lone, unheaded, wide, long, separated or mixed-level tables and any prose", () => {
  const wide = "## Wide\n\n| Area | Decision | Why it was chosen over the alternatives |\n|---|---|---|\n| Layout | Two columns when the reply has room for both | Each table keeps its natural reading width |\n";
  const many = "## Many\n\n| A | B | C | D | E |\n|---|---|---|---|---|\n| 1 | 2 | 3 | 4 | 5 |\n";
  const long = "## Long\n\n| Step | Done |\n|---|---|\n" + "| step | yes |\n".repeat(13);
  const cases = {
    lone: decisions,
    unheaded: "| a | b |\n|---|---|\n| 1 | 2 |\n\n| c | d |\n|---|---|\n| 3 | 4 |\n",
    wide: decisions + "\n" + wide,
    many: decisions + "\n" + many,
    long: decisions + "\n" + long,
    separated: decisions + "\nAnd then, separately:\n\n" + measurements,
    introduced: decisions + "\n## Measurements\n\nTaken on the same column.\n\n| Metric | Value |\n|---|---|\n| Column | 744 px |\n",
    levels: decisions + "\n" + measurements.replace("## ", "### "),
    prose: "## One\n\nA short paragraph.\n\n## Two\n\nAnother short paragraph.\n",
  };
  for (const [name, text] of Object.entries(cases)) {
    const html = draw(text);
    assert.equal(groups(html).length, 0, name + ": " + html);
    assert.doesNotMatch(html, /<section>/, name);
  }
});

test("while a reply streams, a table still being written is never pulled into a row; once it is complete it joins", () => {
  // The last block may still grow, so its table stays where it was written.
  assert.equal(groups(draw(decisions + "\n" + measurements, true)).length, 0);
  // A next block has started, so the table above it is complete.
  const later = draw(decisions + "\n" + measurements + "\nSo", true);
  assert.equal(groups(later).length, 1, later);
  assert.match(later, /<\/div><p>So<\/p>$/);
  // A finished reply is laid out whole.
  assert.equal(groups(draw(decisions + "\n" + measurements)).length, 1);
});

test("a literal identifier keeps its underscores when measuring a table", () => {
  const id = Array(32).fill("a").join("_");
  for (const value of [id, "`" + id + "`"]) {
    const html = draw(decisions + "\n" + decisions.replace("Side by side", value));
    assert.equal(html.match(/<table>/g)?.length, 2);
    assert.equal(groups(html).length, 0, html);
  }
});

test("a header with a mismatched delimiter stays prose outside comparison rows", () => {
  const html = draw(decisions + "\n" + decisions.replace("Area | Choice", "Area | Choice | Status"));
  assert.equal(html.match(/<table>/g)?.length, 1);
  assert.equal(groups(html).length, 0, html);
});

test("a heading containing a pipe is not a comparison table", () => {
  const html = draw(decisions + "\n## Second\n\n### A | B\n---|---\n1 | 2");
  assert.match(html, /<h3>A \| B<\/h3>/);
  assert.equal(groups(html).length, 0, html);
});

test("a heading or list with a pipe after a table stays outside any comparison", () => {
  for (const next of ["### Notes | References", "\n- Notes | References", "> Notes | References"]) {
    const html = draw(decisions + "\n" + measurements + next);
    assert.equal(html.match(/<table>/g)?.length, 2);
    assert.equal(groups(html).length, 0, html);
  }
});

test("blank lines end the table and an escaped pipe under a Setext heading stays prose", () => {
  for (const [body, tables] of [["A | B\n\n---|---\n1 | 2", 1], ["A | B\n---|---\n1 | 2\n\n2025 | notes", 2],
    ["Notes \\| Details\n---", 1]] as const) {
    const html = draw(decisions + "\n## Second\n\n" + body);
    assert.equal(html.match(/<table>/g)?.length, tables, html);
    assert.equal(groups(html).length, 0, html);
  }
});
