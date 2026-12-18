import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { renderToStaticMarkup } from "react-dom/server";

(globalThis as any).matchMedia = () => ({ matches: false });
(globalThis as any).window = { nova: {} };
const { projects, ImportedThread, summary, ProjectList } = await import("../src/project_history");

test("folders combine both providers, newest first, with counts, date and opt-out", () => {
  const items = [
    { key: "claude:a", file:"a", path: "/one/studio", at: 1000 },
    { key: "codex:b", file:"b", path: "/two/studio", at: 2000 },
    { key: "codex:c", file:"c", path: "/one/studio", at: 3000 },
    { key: "claude:d", file:"d", path: "D:\\work\\Atlas", at: 500 },
  ];
  const folders = projects(items.map(item => ({...item, resolved:item.path})));
  assert.deepEqual(folders.map(f=>[f.resolved,f.name,f.count,f.at]),[
    ["/one/studio","studio",2,3000],["/two/studio","studio",1,2000],["D:\\work\\Atlas","Atlas",1,500],
  ]);
  const render = (...paths:string[]) => renderToStaticMarkup(
    <ProjectList folders={folders} excluded={new Set(paths)} toggle={()=>{}} />
  );
  assert.equal(render().match(/checked=""/g)?.length,3);
  assert.equal(render("/one/studio").match(/checked=""/g)?.length,2);
  assert.match(render(), /2 threads/);
  // The epoch was still December 31 west of UTC. Check the displayed local date in full.
  assert.ok(render().includes("Last active " + new Intl.DateTimeFormat(undefined, {dateStyle:"medium"}).format(3000)));
});

test("imported messages stay escaped, with a bounded draft and no active content or composer", () => {
  const messages = [
    {id:1, role:"user", body:"Where is the search box?"},
    {id:2, role:"agent", body:"<img src=x> [site](https://example.invalid) " + "x".repeat(5000)},
  ];
  const draft = summary(messages);
  assert.match(draft,/Where is the search box/);
  assert.match(draft,/example.invalid/);
  assert.ok(draft.length < 1100);
  const html = renderToStaticMarkup(<ImportedThread source={{provider:"claude",model:"sonnet",folder:"/studio"}} messages={messages} start={()=>{}} />);
  assert.match(html, /Imported from Claude Code/);
  assert.match(html, /sonnet/);
  assert.doesNotMatch(html,/Read-only \/ /);
  assert.match(html, /&lt;img/);
  assert.doesNotMatch(html, /<(img|a |script|textarea)/);
  assert.match(html, /Continue in a new thread/);
});

test("older pages skip the file name as well as the vendor id",async () => {
  const {seenKeys} = await import("../src/project_history");
  assert.deepEqual(seenKeys([{key:"codex:abc",file:"rollout-abc",path:"/one",resolved:"/one",at:1}]),["codex:abc","codex:rollout-abc"]);
});

test("continuation pairs the last reply with its question and skips unanswered follow-ups", () => {
  const user = {role:"user",body:"Answered"};
  const agent = {role:"agent",body:"Reply"};
  const pair = summary([user, agent, {role:"user",body:"Pending"}]);
  assert.match(pair,/Answered/);
  assert.match(pair,/Reply/);
  assert.doesNotMatch(pair,/Pending/);
  assert.equal(summary([user]), "");
  assert.equal(summary([agent, user]), "");
});

test("only omitted messages need a history limit notice", () => {
  const render = (truncated:boolean) => renderToStaticMarkup(
    <ImportedThread source={{provider:"codex",model:"test",folder:null,truncated}} messages={[]} start={()=>{}} />
  );
  assert.match(render(true),/2,000 most recent messages/);
  assert.match(render(true), /class="historyLimit"/);
  assert.doesNotMatch(render(false),/2,000/);
});
