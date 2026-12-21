import React, { act, useState } from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire, register } from "node:module";
import type { Data, Subagent } from "../src/api";

register("data:text/javascript," + encodeURIComponent(
  'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }',
));
const { JSDOM } = createRequire(import.meta.url)("jsdom");
const { window } = new JSDOM("<!doctype html><div id='app'></div>", { pretendToBeVisual: true });
const calls: [string, Data][] = [];
window.nova = { call: async (method: string, params: Data) => {
  calls.push([method, params]);
  if (method === "thread_sessions") return [{ id: 2, latest: "Checking routes", status: "running" }];
  return null;
}, listen: () => () => {} };
window.matchMedia = () => ({ matches: true, addEventListener() {}, removeEventListener() {} });
Object.assign(globalThis, { window, document: window.document, matchMedia: window.matchMedia,
  IS_REACT_ACT_ENVIRONMENT: true, requestAnimationFrame: window.requestAnimationFrame, cancelAnimationFrame: window.cancelAnimationFrame });
const { createRoot } = await import("react-dom/client");
const { default: Swarm } = await import("../src/swarm");
const { SideControls } = await import("../src/workbench");
const worker = (id: number, running = false): Subagent => ({
  id: String(id), title: "Task " + id, model: "test", effort: "", worktree: "", running,
  done: !running, stopped: false, failed: false, elapsed_secs: 3,
});
const pending = [{ item: { thread_id: 3, id: "ask", label: "Run tests?", tool: "shell" } }];
const lead = { id: "1", title: "Ship routes", agent: "Lead", elapsed_secs: 20 };
const trace = { from_name: "Review", to_name: "Test", to_is_pilot: false, timestamp: "now",
  status: "Delivered" as const, reply: null, pr_number: null };
const relays = [{ ...trace, id: "a", from_id: "3", to_id: "2", message: "Review routes" },
  { ...trace, id: "b", from_id: "1", to_id: "3", message: "Check tests" }];
function Scene({ agents }: { agents: Subagent[] }) {
  const [selected, select] = useState<string | undefined>("");
  const child = agents.find(a => a.id === selected);
  return <>
    <textarea hidden={selected !== undefined} defaultValue="Draft" />
    {selected !== undefined && <Swarm lead={lead} agents={agents} detail={{ relays }} pending={pending}
      selected={selected} select={select} running stopLead={() => calls.push(["stop", {}])}>
      {child && <SideControls thread="1" child={child} questions={pending.filter(q => String(q.item.thread_id) === child.id)}
        report={assert.fail} swarm />}
    </Swarm>}
  </>;
}

test("inspect, answer, steer and stop the chosen worker, then return to the same draft", async (t) => {
  const root = createRoot(document.getElementById("app")!);
  t.after(() => act(async () => root.unmount()));
  const click = async (label: string) => {
    const button = [...document.querySelectorAll("button")].find(b => b.textContent.includes(label));
    assert.ok(button, label);
    await act(async () => button.click());
  };
  await act(async () => root.render(<Scene agents={[worker(2, true), worker(3, true), worker(4)]} />));
  const draft = document.querySelector("textarea")!;
  draft.setSelectionRange(1, 3);
  const body = () => document.body.textContent;
  for (const word of ["Ship routes", "1 running", "1 needs you", "1 finished", "Checking routes", "Task 4"])
    assert.ok(body().includes(word), word);
  assert.equal(document.querySelector('.swarmTree .NeedsYou')?.textContent, "Needs you");
  await click("Task 3");
  assert.ok(body().includes("Check tests"));
  await click("Approve");
  assert.ok(calls.some(([m, p]) => m === "answer" && p.thread === "3" && p.id === "ask" && p.decision === "allow"));
  await click("Task 2");
  assert.ok(body().includes("Review routes") && !body().includes("Check tests"));
  const send = async () => {
    const input = document.querySelector(".sideComposer textarea")!;
    await act(async () => {
      Object.getOwnPropertyDescriptor(window.HTMLTextAreaElement.prototype, "value")!.set!.call(input, "Try again");
      input.dispatchEvent(new window.Event("input", { bubbles: true }));
    });
    await act(async () => document.querySelector<HTMLButtonElement>(".sideComposer button.send")!.click());
  };
  await send();
  assert.ok(calls.some(([m, p]) => m === "send" && p.thread_id === "2" && p.text === "Try again"));
  // Stop shares the send slot when there is no steer to send.
  await act(async () => document.querySelector<HTMLButtonElement>('.sideComposer .send[title="Stop"]')!.click());
  assert.ok(calls.some(([m, p]) => m === "stopChild" && p.thread === "1" && p.id === "2"));
  await click("Task 4");
  await send();
  assert.ok(calls.some(([m, p]) => m === "session_prompt" && p.session_id === 4 && p.text === "Try again"));
  await click("Stop swarm");
  assert.equal(calls.filter(([m]) => m === "stopChild").length, 1);
  await click("Confirm stop");
  assert.deepEqual(calls.filter(([m]) => m === "stopChild").slice(1).map(([, p]) => p.id), ["2", "3"]);
  assert.ok(calls.some(([m]) => m === "stop"));
  await click("Back to thread");
  assert.equal(document.querySelector("textarea"), draft);
  assert.deepEqual([draft.hidden, draft.value, draft.selectionStart, draft.selectionEnd], [false, "Draft", 1, 3]);
  await act(async () => root.render(<Scene key="fold" agents={[4, 5, 6, 7, 8, 3].map(id => worker(id))} />));
  assert.ok(body().includes("Task 3") && !body().includes("Task 7"));
  await click("2 more");
  assert.ok(body().includes("Task 8"));
});

test("ending the session during an image save cancels the side send", async t => {
  const { queries } = await import("../src/api");
  const root = createRoot(document.getElementById("app")!);
  t.after(() => act(async () => root.unmount()));
  const before = calls.length;
  window.nova.saveImage = async () => {
    queries.cancelSubmissions();
    return "/studio/links.png";
  };
  await act(async () => root.render(<SideControls thread="1" child={worker(2)} questions={[]} report={assert.fail} swarm={false} />));
  const paste = new window.Event("paste", { bubbles:true, cancelable:true });
  Object.assign(paste, { clipboardData: { files: [new File(["image"], "links.png", { type:"image/png" })] } });
  await act(async () => { document.querySelector("textarea")!.dispatchEvent(paste); });
  const send = document.querySelector<HTMLButtonElement>(".sideComposer .send")!;
  assert.equal(send.disabled, false);
  await act(async () => send.click());
  assert.equal(calls.slice(before).some(([method]) => method === "send"), false);
});
