// @vitest-environment jsdom
import React, { act } from "react";
import { flushSync } from "react-dom";
import { createRoot } from "react-dom/client";
import { afterEach, beforeEach, expect, onTestFinished, test, vi } from "vitest";
import { queries, useQuery } from "../src/api";
import { QueryStore } from "../src/queries";
import { Follow, ProjectFiles, Host, notice, OfflineBanner } from "../src/message_base";
import { Approval, Transcript } from "../src/thread";
import { Station } from "../src/pages";
import { ReviewPanel } from "../src/review_panel";
import { PilotModel } from "../src/roster";
import Reply, { blocks, createBlockParser } from "../src/markdown";

vi.hoisted(() => { window.nova = { call: vi.fn(), listen: () => () => {} }; window.matchMedia = () => ({ matches: true }); });
vi.mock("../src/file_preview", async (original) => {
  const view = await original();
  return { ...view, InlineFile(props) {
    if (props.data.title === "Broken") throw Error("Failed renderer");
    return <view.InlineFile {...props} />;
  } };
});
const draws = vi.hoisted(() => vi.fn());
vi.mock("../src/message", async (original) => {
  const actual = await original();
  return { ...actual, Message(props) {
    draws(props.text);
    return <actual.Message {...props} />;
  } };
});

let host, root;
beforeEach(() => {
  vi.stubGlobal("IS_REACT_ACT_ENVIRONMENT", true);
  vi.stubGlobal("ResizeObserver", class { observe() {} unobserve() {} disconnect() {} });
  vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(640);
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(16000);
  vi.spyOn(HTMLElement.prototype, "offsetHeight", "get").mockImplementation(function () {
    // The spacer spans all measured and estimated rows, not just one turn.
    if (this.matches(".longList > div")) return parseFloat(this.style.height);
    return this.classList.contains("transcript") ? 640 : 160;
  });
  const setTop = Object.getOwnPropertyDescriptor(Element.prototype, "scrollTop").set;
  vi.spyOn(Element.prototype, "scrollTop", "set").mockImplementation(function (value) {
    setTop.call(this, Math.min(value, this.scrollHeight - this.clientHeight));
  });
  host = document.body.appendChild(document.createElement("div"));
  root = createRoot(host);
  draws.mockClear();
});
afterEach(() => {
  act(() => root.unmount());
  queries.dispatch("offline");
  queries.dispatch("online");
  window.nova.call.mockReset();
  host.remove();
  vi.restoreAllMocks();
  vi.unstubAllGlobals();
});

const request = { item: { id: "ask", thread_id: 7, label: "Choose a project" } };
const action = text => [...host.querySelectorAll("button")].find(b => b.textContent === text);
const submit = () => host.querySelector("form").requestSubmit();

test("a form submit before the last step cannot send a partial answer", async () => {
  const question = { ...request, vendor: true, fields: [{ id: "name" }, { id: "extras", type: "picks", options: ["Docs"] }] };
  await act(async () => root.render(<Approval question={question} refresh={vi.fn()} />));
  host.querySelector("input").value = "Draft";
  await act(async () => submit());
  expect(window.nova.call).not.toHaveBeenCalled();
});

test("Next cannot submit an already filled last step", async () => {
  const question = { ...request, vendor: true, fields: [{ id: "name" }, { id: "branch" }] };
  await act(async () => root.render(<Approval question={question} refresh={vi.fn()} />));
  host.querySelector("input").value = "Studio";
  await act(async () => action("Next").click());
  host.querySelector('[name="branch"]').value = "main";
  await act(async () => action("Back").click());
  // Chromium commits the step change before the click's default action.
  document.addEventListener("click", () => flushSync(() => {}), { once: true });
  await act(async () => action("Next").click());
  expect(window.nova.call).not.toHaveBeenCalled();
  await act(async () => action("Send answers").click());
  expect(window.nova.call).toHaveBeenCalledOnce();
});

test("a pending decline cannot advance past an empty required field", async () => {
  const question = { ...request, vendor: true, fields: [{ id: "name" }, { id: "branch" }] };
  const decline = Promise.withResolvers();
  window.nova.call.mockReturnValueOnce(decline.promise).mockResolvedValueOnce({ pending: [question] });
  await act(async () => root.render(<Approval question={question} refresh={vi.fn()} />));
  await act(async () => action("Decline").click());
  const next = action("Next");
  expect(next.disabled).toBe(true);
  await act(async () => next.click());
  await act(async () => decline.reject(Error("Decline failed")));
  expect(host.querySelector("fieldset:not([hidden]) input").name).toBe("name");
  expect(next.disabled).toBe(false);
  host.querySelector("input").value = "Studio";
  await act(async () => next.click());
  expect(host.querySelector("fieldset:not([hidden]) input").name).toBe("branch");
});

test("failed reply and Home reads keep the draft until a manual retry succeeds", async () => {
  const question = { ...request, vendor: true, fields: [{ id: "name" }] };
  function Thread() {
    const { data } = useQuery("home");
    return data?.pending.map(q => <Approval key={q.item.id} question={q} refresh={() => queries.refresh(["home"])} />);
  }
  const bridge = window.nova.call.mockResolvedValueOnce({ pending: [question] })
    .mockRejectedValueOnce(Error("Delivery failed")).mockRejectedValue(Error("Status unavailable"));
  await act(async () => root.render(<Thread />));
  const input = host.querySelector("input");
  input.value = "Studio";
  await act(async () => submit());
  expect(bridge.mock.calls[2][0]).toBe("home");
  expect(host.querySelector("input")).toBe(input);
  await act(async () => queries.dispatch("peers://device_question"));
  expect(queries.query("home").getSnapshot().error).toBe("Status unavailable");
  expect(host.querySelector("input").value).toBe("Studio");
  expect(host.querySelector('[role="alert"]').textContent).toBe("Delivery failed");
  const answers = () => bridge.mock.calls.filter(([method]) => method === "answer");
  expect(answers()).toHaveLength(1);
  bridge.mockResolvedValueOnce(true).mockResolvedValueOnce({ pending: [] });
  await act(async () => action("Send answers").click());
  expect(answers()).toEqual(Array(2).fill(["answer", { thread: "7", id: "ask", decision: "reply", answers: { name: "Studio" } }]));
  expect(host.querySelector("form")).toBeNull();
});

test("an incomplete answer keeps every field for correction", async () => {
  const question = { ...request, vendor: true, fields: [
    { id: "name", label: "Name" }, { id: "extras", label: "Extras", type: "picks", options: ["Tests", "Docs"] },
  ] };
  const refresh = vi.fn();
  window.nova.call.mockRejectedValueOnce(Error("Question expired or incomplete"))
    .mockResolvedValueOnce({ pending: [question] }).mockResolvedValueOnce(true);
  await act(async () => root.render(<Approval question={question} refresh={refresh} />));
  const name = host.querySelector("input");
  name.value = "Draft";
  await act(async () => action("Next").click());
  const extras = host.querySelectorAll("input[type=checkbox]");
  await act(async () => { extras[0].click(); submit(); });
  expect(host.querySelector('[role="alert"]').textContent).toMatch(/check your answers/i);
  expect(name.value).toBe("Draft");
  expect(extras[0].checked).toBe(true);
  await act(async () => action("Back").click());
  name.value = "Studio";
  await act(async () => action("Next").click());
  await act(async () => { extras[1].click(); submit(); });
  expect(window.nova.call).toHaveBeenLastCalledWith("answer", {
    decision: "reply", id: "ask", thread: "7", answers: { name: "Studio", extras: ["Tests", "Docs"] },
  });
  expect(refresh).toHaveBeenCalledOnce();
  expect(host.querySelector('[role="alert"]')).toBeNull();
});

test("an expired question refreshes and explains the disappearance even with the same id elsewhere", async () => {
  const explain = vi.spyOn(notice, "background").mockImplementation(() => {});
  const refresh = vi.fn(() => root.render(null));
  window.nova.call.mockRejectedValueOnce(Error("Question expired or incomplete"))
    .mockResolvedValueOnce({ pending: [{ item: { ...request.item, thread_id: 8 } }] });
  await act(async () => root.render(<Approval question={request} refresh={refresh} />));
  await act(async () => action("Decline").click());
  expect(refresh).toHaveBeenCalledOnce();
  expect(explain).toHaveBeenCalledWith("fail", expect.stringMatching(/no longer open/i));
  expect(host.querySelector("form")).toBeNull();
});

test("a run that ended stays closed even when the pending list is unavailable", async () => {
  const explain = vi.spyOn(notice, "background").mockImplementation(() => {});
  const refresh = vi.fn();
  const ended = "That question is no longer open: its run ended.";
  window.nova.call.mockRejectedValueOnce(Error(ended)).mockRejectedValue(Error("Offline"));
  await act(async () => root.render(<Approval question={{ ...request, device: true }} refresh={refresh} />));
  await act(async () => action("Approve").click());
  expect(explain).toHaveBeenCalledWith("fail", ended);
  expect(refresh).toHaveBeenCalledOnce();
  expect(action("Decline").disabled).toBe(true);
});

test.each(["thread", "Control"])("an open device approval in %s retries only by hand and locks through refresh", async surface => {
  const question = { item: { ...request.item, id: "device:ask" }, device: true };
  const refresh = vi.fn(), retry = Promise.withResolvers();
  const home = { pending: [question], workbench: { threads: [] }, channels: [], pilots: [], spaces: [], projects: [] };
  await act(async () => root.render(surface === "thread" ? <Approval question={question} refresh={refresh} />
    : <Station page="Control" visible home={home} machines={[]} jobs={{ jobs: [] }} refresh={refresh} />));
  const bridge = window.nova.call.mockClear();
  bridge.mockRejectedValueOnce(Error("Could not reach that computer. Try again when it is online."))
    .mockResolvedValueOnce(home).mockReturnValueOnce(retry.promise);
  const deny = action(surface === "thread" ? "Decline" : "Deny");
  await act(async () => action("Approve").click());
  expect(host.querySelector('[role="alert"]').textContent).toContain("Try again when it is online");
  expect(action("Approve").disabled).toBe(false);
  const repeat = new KeyboardEvent("keydown", { key: "Enter", repeat: true, bubbles: true, cancelable: true });
  action("Approve").dispatchEvent(repeat);
  expect(repeat.defaultPrevented).toBe(true);
  expect(bridge.mock.calls.map(([method]) => method)).toEqual(["answer", "home"]);
  await act(async () => { action("Approve").click(); deny.click(); });
  expect(deny.disabled).toBe(true);
  expect(action("Approve").disabled).toBe(true);
  await act(async () => retry.resolve(true));
  await act(async () => deny.click());
  expect(refresh).toHaveBeenCalledOnce();
  expect(bridge).toHaveBeenCalledTimes(3);
  expect(bridge).toHaveBeenLastCalledWith("answer", { thread: "7", id: "device:ask", decision: "allow" });
});

function Decisions() {
  const { data } = useQuery("home");
  const [thread, open] = React.useState();
  const refresh = () => queries.refresh(["home"]);
  if (!data) return null;
  if (!thread) return <Station page="Control" visible home={data} machines={[]} jobs={{ jobs: [] }}
    refresh={refresh} go={(_, id) => open(id)} />;
  return <>
    <button onClick={() => open()}>Control</button>
    {data.pending.filter(q => String(q.item.thread_id) === thread).map(q =>
      <Approval key={q.item.id} question={q} refresh={refresh} />)}
  </>;
}

const localHome = { pending: [request], workbench: { threads: [] }, channels: [], pilots: [], spaces: [], projects: [] };
const review = () => host.querySelector(".approvalRow .wide").click();
const answersSent = () => window.nova.call.mock.calls.filter(([name]) => name === "answer");

test.each(["pending", "retained"])("Review cannot resubmit a %s Control decision", async phase => {
  const attempt = Promise.withResolvers();
  let unavailable = false;
  window.nova.call.mockImplementation(async method => {
    if (method === "answer") return attempt.promise;
    if (method === "home" && unavailable) throw Error("Status unavailable");
    if (method === "home") return localHome;
  });
  await act(async () => root.render(<Decisions />));
  await act(async () => action("Approve").click());
  if (phase === "pending") {
    await act(async () => review());
    await act(async () => submit());
    expect(answersSent()).toHaveLength(1);
    expect(action("Approve").disabled).toBe(true);
  }
  unavailable = true;
  await act(async () => attempt.resolve(true));
  expect(queries.query("home").getSnapshot().error).toBe("Status unavailable");
  if (phase === "retained") await act(async () => review());
  await act(async () => submit());
  expect(answersSent()).toHaveLength(1);
  expect(action("Decline").disabled).toBe(true);
  unavailable = false;
  await act(async () => queries.refresh(["home"]));
  expect(action("Approve").disabled).toBe(true);
  await act(async () => action("Control").click());
  expect(action("Deny").disabled).toBe(true);
});

test("a rejected Control decision unlocks Review for a manual retry", async () => {
  const attempt = Promise.withResolvers();
  window.nova.call.mockImplementation(async method => method === "answer" ? attempt.promise : localHome);
  await act(async () => root.render(<Decisions />));
  await act(async () => action("Approve").click());
  await act(async () => review());
  expect(action("Approve").disabled).toBe(true);
  await act(async () => attempt.reject(Error("Delivery failed")));
  expect(host.querySelector('[role="alert"]').textContent).toBe("Delivery failed");
  expect(action("Approve").disabled).toBe(false);
  expect(answersSent()).toHaveLength(1);
  window.nova.call.mockResolvedValueOnce(true);
  await act(async () => action("Decline").click());
  expect(answersSent()).toHaveLength(2);
  expect(action("Approve").disabled).toBe(true);
});

test("Home clears a decision only when its own thread and question disappear", async () => {
  const other = { item: { ...request.item, thread_id: 8 } };
  let home = localHome;
  window.nova.call.mockImplementation(async method => method === "answer" ? true : home);
  await act(async () => root.render(<Decisions />));
  await act(async () => action("Approve").click());
  expect(action("Approve").disabled).toBe(true);
  home = { ...localHome, pending: [other] };
  await act(async () => queries.refresh(["home"]));
  expect(action("Approve").disabled).toBe(false);
  home = localHome;
  await act(async () => queries.refresh(["home"]));
  expect(action("Approve").disabled).toBe(false);
});

test.each(["answer", "home"])("a late %s result cannot unlock a reused question in a new session", async phase => {
  const old = Promise.withResolvers();
  window.nova.call.mockImplementation(async method => method === "answer" ? old.promise : localHome);
  await act(async () => root.render(<Decisions />));
  await act(async () => action("Approve").click());
  const check = Promise.withResolvers();
  if (phase === "home") {
    window.nova.call.mockReturnValueOnce(check.promise);
    await act(async () => old.reject(Error("Old session")));
    expect(window.nova.call.mock.calls.at(-1)[0]).toBe("home");
  }
  await act(async () => queries.dispatch("account://changed", { signed_in: true, person: { id: phase } }));
  expect(action("Approve").disabled).toBe(false);
  window.nova.call.mockResolvedValueOnce(true);
  await act(async () => action("Approve").click());
  expect(answersSent()).toHaveLength(2);
  const count = window.nova.call.mock.calls.length;
  await act(async () => phase === "answer" ? old.reject(Error("Old session")) : check.resolve(localHome));
  expect(window.nova.call.mock.calls).toHaveLength(count);
  expect(host.querySelector('[role="alert"]')).toBeNull();
  expect(action("Deny").disabled).toBe(true);
});

test("the review picker offers only visible agents the engine can hold to reads", async () => {
  const providers = ["claude", "codex", "gemini", "pi"].map(id => ({
    id, name: id, models: [{ id: "default", name: id + " model", efforts: ["low", "high"] }],
  }));
  const review = { state: "idle", findings: [], reviewers: ["claude", "codex"], suggested: { provider: "claude" } };
  window.nova.call.mockImplementation(async method => method === "models" ? { providers, configured: providers.map(p => p.id) } : review);
  await act(async () => root.render(<ReviewPanel thread="17" open={vi.fn()} prefs={{ hidden: ["codex"] }} />));
  await act(async () => host.querySelector(".reviewBar .model").click());
  await act(async () => document.querySelector(".picker .pickModel").click());
  expect([...document.querySelectorAll(".picker .pickProvider h4")].map(h => h.textContent)).toEqual(["claude"]);
});

async function pilotPicker(surface, initial = {}, { save, refreshed, efforts = ["low", "high"], codex = "default" } = {}) {
  const providers = ["claude", "codex"].map(id => ({
    id, name: id, models: [{ id: id === "codex" ? codex : "default", name: id + " model", efforts, recommended: efforts[0] }],
  }));
  const pilot = { id: "scout", name: "Scout", role: "Review", agent: "claude", model: "default", effort: "low", ...initial };
  const saves = [];
  let stored = pilot;
  window.nova.call.mockImplementation(async (method, params) => {
    if (method !== "pilot") return;
    saves.push(params);
    await save;
    stored = params.draft;
    return params.draft;
  });
  function View() {
    const [current, update] = React.useState(pilot);
    const [open, show] = React.useState(false);
    const refresh = async () => {
      const saved = stored;
      await refreshed;
      update(saved);
    };
    const provider = providers.find(p => p.id === current.agent);
    return surface === "DM"
      ? <PilotModel pilot={current} provider={provider} providers={providers} refresh={refresh} open={open} show={show} />
      : <Station page="Thread" compact visible pilot={current} refresh={refresh} providers={providers}
          edit={surface === "editor" ? "Edit Pilot" : ""} form={vi.fn()}
          machines={[{ this: true, providers }]} home={{ pilots: [current], channels: [], spaces: [], projects: [] }} />;
  }
  await act(async () => root.render(<View />));
  const trigger = surface === "editor" ? ".pilotSheet .modelEffort" : ".modelEffort, .model";
  await act(async () => host.querySelector(trigger).click());
  await act(() => vi.dynamicImportSettled());
  return { picker: document.querySelector(".menu.picker"), pilot, saves };
}

test.each(["details", "DM"])("Pilot %s keeps the new provider through a delayed save and refresh", async surface => {
  const first = Promise.withResolvers(), home = Promise.withResolvers();
  const { picker, saves } = await pilotPicker(surface, {}, { save: first.promise, refreshed: home.promise, codex: "sol" });
  await act(async () => picker.querySelector(".pickModel").click());
  await act(async () => picker.querySelectorAll(".modelRow button")[1].click());
  const adjust = key => act(async () => {
    picker.querySelector(".effortTrack").dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true }));
  });
  await adjust("End");
  expect(saves).toHaveLength(1);
  await act(async () => first.resolve());
  expect(saves.map(({ draft }) => [draft.agent, draft.model, draft.effort])).toEqual([
    ["codex", "sol", "low"], ["codex", "sol", "high"],
  ]);
  await adjust("Home");
  await act(async () => home.resolve());
  expect(saves[2].draft).toMatchObject({ agent: "codex", model: "sol", effort: "low" });
  expect(picker.querySelector(".pickModel").textContent).toBe("codex model");
});

test("a failed Pilot model save restores the previous selection and reports the error", async () => {
  const first = Promise.withResolvers();
  const { picker } = await pilotPicker("details", {}, { save: first.promise });
  await act(async () => picker.querySelector(".pickModel").click());
  await act(async () => picker.querySelectorAll(".modelRow button")[1].click());
  expect(picker.querySelector(".pickModel").textContent).toBe("codex model");
  await act(async () => first.reject(Error("Provider unavailable")));
  expect(picker.querySelector(".pickModel").textContent).toBe("claude model");
  expect(host.querySelector('[role="alert"]').textContent).toBe("Provider unavailable");
});

test("reselecting a Pilot's current model keeps its custom effort", async () => {
  const { picker, saves } = await pilotPicker("details", { effort: "high" });
  await act(async () => picker.querySelector(".pickModel").click());
  await act(async () => picker.querySelector("[data-current]").click());
  expect(picker.querySelector('[aria-checked="true"]').getAttribute("aria-label")).toBe("High");
  expect(saves).toHaveLength(0);
});

test("Escape after a model without effort closes only the Pilot picker", async () => {
  const { picker, saves } = await pilotPicker("editor", {}, { efforts: [] });
  await act(async () => picker.querySelector(".pickModel").click());
  await act(async () => picker.querySelectorAll(".modelRow button")[1].click());
  await act(async () => new Promise(resolve => requestAnimationFrame(resolve)));
  expect(picker.contains(document.activeElement)).toBe(true);
  await act(async () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  expect(picker.isConnected).toBe(false);
  expect(host.querySelector(".pilotSheet .modelEffort").textContent).toContain("codex model");
  expect(saves).toHaveLength(0);
});

for (const surface of ["details", "DM", "editor"]) {
  test.each([["claude", "default"], ["claude", "retired"], ["missing", "default"]])(
    `Pilot ${surface} can switch provider and adjust effort from %s/%s`, async (agent, model) => {
      const { picker, pilot, saves } = await pilotPicker(surface, { agent, model });
      expect(picker).toBeTruthy();
      if (agent === "claude" && model === "default") {
        expect(picker.querySelector(".effortTrack")).toBeTruthy();
        await act(async () => picker.querySelector(".pickModel").click());
      }
      expect([...picker.querySelectorAll(".pickProvider h4")].map(h => h.textContent)).toEqual(["claude", "codex"]);
      expect(picker.contains(document.activeElement)).toBe(true);
      expect(saves).toHaveLength(0);
      await act(async () => picker.querySelectorAll(".modelRow button")[1].click());
      const draft = { ...pilot, agent: "codex", model: "default" };
      if (surface !== "editor") expect(saves).toEqual([{ id: pilot.id, draft }]);
      expect(picker.querySelector(".pickModel").textContent).toBe("codex model");
      await act(async () => {
        picker.querySelector(".effortTrack").dispatchEvent(new KeyboardEvent("keydown", { key: "End", bubbles: true }));
      });
      if (surface === "editor") {
        expect(saves).toHaveLength(0);
        await act(async () => host.querySelector(".pilotSheet .primary").click());
      }
      expect(saves.at(-1)).toEqual({ id: pilot.id, draft: { ...draft, effort: "high" } });
    });
}

test("running subagents stay accessible across steers while the lead thinks or runs a command", async () => {
  const agents = ["Tests", "Docs", "Finished"].map((title, i) => ({ id: String(i), title, running: i < 2 }));
  const user = (id, body) => ({ id, role: "user", kind: "text", body, created_at: id * 1000 });
  const row = (id, event) => ({ id, role: "assistant", kind: event.type, body: JSON.stringify(event), created_at: id * 1000 });
  const props = { artifacts: [], open: vi.fn(), stopAgents: vi.fn(), stopAgent: vi.fn(), stopTurn: vi.fn() };
  const messages = [user(1, "Check both"), row(2, { type: "step", kind: "tool", label: "Waited for a thread", status: "running" })];
  const draw = (children = agents, working = true) => act(async () => root.render(
    <Transcript {...props} messages={[...messages]} agents={children} working={working} live="" />));
  const lines = () => [...host.querySelectorAll(".waitingOn")];
  await draw();
  expect(lines()).toHaveLength(1);
  expect(lines()[0].textContent).toContain("Waiting on 2 subagents");
  messages.push(user(3, "Include examples"), user(4, "Keep it short"));
  await draw();
  expect(host.textContent).toContain("Thinking");
  expect(host.textContent).toContain("2 subagents running");
  expect(host.textContent).not.toContain("Waiting on");
  messages.push(row(5, { type: "thinking", delta: "Checking" }));
  await draw();
  expect(lines()).toHaveLength(1);
  await act(async () => action("Details").click());
  await act(() => vi.dynamicImportSettled());
  const dialog = document.querySelector(".backgroundWork");
  expect([...dialog.querySelectorAll(".bgTitle")].map(el => el.textContent)).toEqual(["Tests", "Docs"]);
  expect([...dialog.querySelectorAll(".bgState")].map(el => el.textContent)).toEqual(["Running", "Running"]);
  await act(async () => [...dialog.querySelectorAll("button")].find(b => b.textContent === "Stop").click());
  expect(props.stopAgent).toHaveBeenCalledWith("0");
  await act(async () => dialog.querySelector(".close").click());
  messages.push(row(6, { type: "step", kind: "term", target: "npm test", status: "running" }));
  await draw(agents.slice(1));
  expect(lines()).toHaveLength(2);
  expect(host.textContent).toContain("1 subagent running");
  const stop = text => lines().find(line => line.textContent.includes(text)).querySelector("button:last-child").click();
  stop("Docs");
  expect(props.stopAgents).toHaveBeenCalledOnce();
  expect(props.stopTurn).not.toHaveBeenCalled();
  stop("npm test");
  expect(props.stopTurn).toHaveBeenCalledOnce();
  await draw(agents.slice(1), false);
  expect(lines()).toHaveLength(1);
  await draw(agents.slice(2), false);
  expect(lines()).toHaveLength(0);
});

test("cleanup and changed files stay above the final answer, even when the only step follows it", async () => {
  const messages = [
    { id: 1, role: "user", kind: "text", body: "Fix it", created_at: 0 },
    { id: 2, role: "assistant", kind: "text", body: "Fixed.", created_at: 1000 },
    { id: 3, role: "assistant", kind: "step", body: "Ran  cleanup", created_at: 2000 },
  ];
  const turns = [{ id: 1, files: [{ name: "app.ts", add: 2, del: 1 }] }];
  await act(async () => root.render(<Transcript thread="17" messages={messages} turns={turns}
    working={false} live="" artifacts={[]} open={vi.fn()} />));
  await act(() => vi.dynamicImportSettled());
  expect(host.querySelector(".steps .head").textContent).toMatch(/^Worked for/);
  const order = () => [...host.querySelectorAll(".steps, .changed, article")].map(el => el.className || el.tagName);
  expect(order()).toEqual(["steps", "changed", "ARTICLE"]);
  act(() => host.querySelector(".steps .head").click());
  expect(host.querySelector(".steps").textContent).toContain("cleanup");
  expect(order()).toEqual(["steps", "changed", "ARTICLE"]);
  expect(host.querySelector("article").textContent).toBe("Fixed.");
});

test("streaming commentary keeps one live subagent status while the store catches up", async () => {
  const agents = [{ id: "7", running: true, title: "Run checks" }];
  const messages = [
    { id: 1, role: "user", kind: "text", body: "Review it", created_at: 0 },
    { id: 2, role: "assistant", kind: "step", body: "Waited for a thread", created_at: 1000 },
  ];
  const stop = vi.fn();
  const draw = () => act(async () => root.render(<Transcript messages={[...messages]} working
    live="Checking progress." artifacts={[]} open={vi.fn()} agents={agents} stopAgents={stop} />));
  await draw();
  expect(host.querySelector("article.streaming").textContent).toBe("Checking progress.");
  expect(host.querySelectorAll(".waitingOn")).toHaveLength(1);
  expect(host.querySelector(".waitingOn").textContent).toContain("Run checks");
  expect(host.textContent).not.toContain("Waited for a thread");
  act(() => action("Stop").click());
  expect(stop).toHaveBeenCalledOnce();
  messages.push({ id: 3, role: "assistant", kind: "text", body: "Checking progress.", created_at: 2000 });
  await draw();
  expect(host.querySelectorAll(".waitingOn")).toHaveLength(1);
  expect(host.querySelector(".waitingOn").textContent).toContain("Run checks");
});

test("a turn without edits never inherits the working diff", async () => {
  const messages = ["Edit config", "Explain it"].map((body, id) => ({ id: id + 1, role: "user", body, created_at: id }));
  const turns = [{ id: 1, files: [{ name: ".editorconfig", add: 1, del: 0 }] }];
  await act(async () => root.render(<Transcript messages={messages} turns={turns} working={false} live=""
    changes={[{ name: "unrelated.txt", add: 1, del: 0 }]} artifacts={[]} open={vi.fn()} />));
  await act(() => vi.dynamicImportSettled());
  expect(host.querySelector('[data-turn="1"] .changed')?.textContent).toContain(".editorconfig");
  expect(host.querySelectorAll(".changed")).toHaveLength(1);
  expect(host.textContent).not.toContain("unrelated.txt");
});

test("turn Review scopes the live diff, even across tabs, and fails closed on stale turns", async () => {
  const { Workbench } = await import("../src/workbench");
  const changes = [
    { name: "unrelated.txt", add: 50, del: 9 },
    { name: ".editorconfig", add: 2, del: 1 },
    { name: "nested/.editorconfig", add: 7, del: 3 },
  ];
  const turns = [{ id: 1, files: [changes[1]] }, { id: 2, files: [changes[0]] }];
  const messages = ["Edit config", "Edit notes"].map((body, id) => ({ id: id + 1, role: "user", body, created_at: id }));
  const open = vi.fn();
  await act(async () => root.render(<Transcript thread="17" root="/app" messages={messages} turns={turns}
    working={false} live="" artifacts={[]} open={open} />));
  await act(() => vi.dynamicImportSettled());
  const card = host.querySelector('[data-turn="1"] .changed');
  await act(async () => card.querySelector(".line button").click());
  const review = open.mock.lastCall[0];
  await act(async () => card.querySelector(".wide").click());
  const file = open.mock.lastCall[0];
  window.nova.call.mockResolvedValue(null);
  const render = async (panel, props = {}) => {
    await act(async () => root.render(<Workbench scope={{ thread: "17" }} folder="/app" panel={panel}
      changes={changes} turns={turns} open={open} prefs={{}} traces={[]} {...props} />));
    await act(() => vi.dynamicImportSettled());
  };
  const files = () => Array.from(host.querySelectorAll(".filehead"), b => b.closest("section").id);
  const codeReview = () => host.querySelector('[title="Review these changes before you merge"]');
  await render(review);
  expect(files()).toEqual(["diff-.editorconfig"]);
  expect(host.querySelector(".line .stats").textContent).toBe("+2 −1");
  expect(codeReview()).toBeNull();
  expect(window.nova.call.mock.calls.filter(([m]) => m === "read").map(([, p]) => p.name)).toEqual([".editorconfig"]);
  await render({ tool: "Traces" });
  await act(async () => action("Changes").click());
  await render(open.mock.lastCall[0]);
  expect(files()).toEqual(["diff-.editorconfig"]);
  for (const props of [{ turns: [] }, { changes: [changes[0]] }, { scope: { thread: "18" } }, { folder: "/other" }]) {
    await render(review, props);
    expect(files()).toEqual([]);
    expect(host.textContent).toContain("No changes");
    expect(codeReview()).toBeNull();
  }
  await render({ tool: "Changes" });
  expect(files()).toEqual(changes.map(c => "diff-" + c.name));
  expect(codeReview()).toBeTruthy();
  await render(file);
  expect(files()).toEqual(["diff-.editorconfig"]);
});

function thread(count) {
  const messages = Array.from({ length: count }, (_, id) => ({
    id, role: "user", body: "Prompt " + id, created_at: id,
  }));
  const open = vi.fn();
  return (live) => act(async () => {
    root.render(<Transcript messages={messages} working live={live} changes={[]} artifacts={[]}
      agents={[]} stopAgents={() => {}} open={open} />);
  });
}

async function previews(...titles) {
  const messages = titles.map((title, i) => ({
    id: i + 1, role: "agent", kind: "widget", created_at: i, body: JSON.stringify({
      type: "widget", kind: "artifact", data: { artifact_id: i + 1, title, language: "json" },
    }),
  }));
  await act(async () => root.render(<Transcript messages={messages} working thread="7"
    live="Still here" changes={[]} artifacts={[]} open={vi.fn()} />));
  await act(() => vi.dynamicImportSettled());
}

test("a broken inline viewer leaves its sibling card and reply mounted", async () => {
  window.nova.call.mockResolvedValue('{"ok":true}');
  await previews("Broken", "Working");
  // Both cards draw after their lazy viewer and its read: one import tick is not always enough when another spec file
  // runs beside this one, so wait for them.
  await vi.waitFor(() => {
    expect(host.querySelector('[role="status"]')?.textContent).toContain("Broken");
    expect(host.querySelector(".inlineFile .jsonValue")?.textContent).toContain("true");
  });
  expect(host.textContent).toContain("Still here");
});

test("a retained artifact chip waits for a fresh read after its host reconnects", async () => {
  const open = vi.fn();
  const messages = [{ id: 1, role: "user", body: "Report", created_at: 1 }];
  const artifacts = [{ id: 9, turn_id: 1, thread: "7", title: "Report", kind: "code", language: "json", path: "" }];
  const draw = online => act(async () => root.render(
    <Host.Provider value={{ thread: "7", online }}>
      <Transcript key="7" thread="7" messages={messages} artifacts={artifacts} working={false} live="" changes={[]} open={open} />
    </Host.Provider>,
  ));
  const pending = Promise.withResolvers();
  window.nova.call.mockResolvedValueOnce('{"old":true}').mockReturnValueOnce(pending.promise)
    .mockResolvedValueOnce('{"fresh":true}');
  await draw(true);
  await act(async () => host.querySelector('[aria-label="Preview in chat: Report.json"]').click());
  await act(() => vi.dynamicImportSettled());
  await vi.waitFor(() => expect(host.querySelector(".inlineFile .jsonValue")?.textContent).toContain("true"));
  await act(async () => action("Source").click());
  expect(host.querySelector(".fileSource").textContent).toContain("old");
  await draw(false);
  expect(host.textContent).toContain("Host computer offline");
  expect(action("Expand").disabled).toBe(true);
  expect(window.nova.call).toHaveBeenCalledTimes(1);
  await draw(true);
  action("Expand").click();
  expect.soft(open).not.toHaveBeenCalled();
  expect.soft(host.textContent).not.toContain("old");
  expect.soft(action("Expand").disabled).toBe(true);
  await act(async () => pending.reject(Error("Read refused")));
  expect(host.textContent).toContain("Read refused");
  expect(action("Expand").disabled).toBe(true);
  await draw(false);
  await draw(true);
  expect(window.nova.call.mock.calls).toEqual(Array(3).fill(["artifact", { thread: "7", id: 9 }]));
  action("Expand").click();
  expect(open).toHaveBeenCalledWith(expect.objectContaining({ thread: "7", source: '{"fresh":true}' }));
});

async function inlineFile(path) {
  const messages = [{ id: 1, role: "agent", kind: "widget", created_at: 1, body: JSON.stringify({
    type: "widget", kind: "file", data: { path },
  }) }];
  const open = vi.fn();
  await act(async () => root.render(<Transcript messages={messages} thread="7" working={false}
    live="" changes={[]} artifacts={[]} open={open} />));
  await act(() => vi.dynamicImportSettled());
  return open;
}

test("expanding same-named files and published reports isolates Source and JSON folds across cards", async () => {
  const { Workbench } = await import("../src/workbench");
  const messages = [
    { kind: "file", data: { path: "Report.json" } },
    ...[2, 3].map(artifact_id => ({ kind: "artifact", data: { artifact_id, title: "Report", language: "json" } })),
  ].map((widget, id) => ({ id: id + 1, role: "agent", kind: "widget", created_at: id,
    body: JSON.stringify({ type: "widget", ...widget }) }));
  let disk = 47;
  window.nova.call.mockImplementation(async (method, params) => {
    if (method === "artifact") return JSON.stringify({ sales: { published: params.id } });
    if (method === "file_locate") return { path: params.path, size: 21, modified: disk, opens: true };
    if (method === "thread_file") return { mime: "text/plain", data: btoa(JSON.stringify({ sales: { disk } })) };
  });
  function Scene({ rev }) {
    const [panel, open] = React.useState();
    return <>
      <Transcript messages={messages} thread="7" working={false} live="" changes={[]} artifacts={[]} open={open} />
      {panel && <Workbench scope={{ thread: "7" }} panel={panel} open={open} prefs={{}} changes={[]} traces={[]} rev={rev} />}
    </>;
  }
  const draw = rev => act(async () => root.render(<Scene rev={rev} />));
  await draw(0);
  await act(() => vi.dynamicImportSettled());
  const expand = i => act(async () => host.querySelectorAll(".inlineFile")[i].querySelector(".genuiHead button").click());
  const branch = () => host.querySelector(".bench .jsonKids .jsonToggle");
  await expand(0);
  await act(() => vi.dynamicImportSettled());
  await act(async () => branch().click());
  expect(host.querySelector(".bench .jsonValue").textContent).toBe("47");
  disk = 48;
  await draw(1);
  expect(host.querySelector(".bench .jsonValue").textContent).toBe("48");

  await expand(1);
  expect.soft(branch().getAttribute("aria-expanded")).toBe("false");
  expect.soft(branch().textContent).toContain("published: 2");
  await act(async () => host.querySelector(".bench .fileMode button:last-child").click());
  expect(host.querySelector(".bench .fileSource").textContent).toContain('"published":2');
  await expand(2);
  expect.soft(host.querySelector(".bench .fileSource")).toBeNull();
  expect.soft(branch()?.textContent).toContain("published: 3");
  await expand(0);
  expect.soft(branch()?.textContent).toContain("disk: 48");
});

test("oversized inline files offer neither a view toggle nor system actions", async () => {
  window.nova.call.mockResolvedValue({ path: "large.json", size: 10_000_000, opens: true });
  await inlineFile("large.json");
  await vi.waitFor(() => expect(host.textContent).toContain("Too large to preview"));
  expect(host.querySelector(".inlineFile .fileActions, .inlineFile .fileMode")).toBeNull();
  expect(window.nova.call.mock.calls.map(([method]) => method)).toEqual(["file_locate"]);
});

test("invalid inline JSON switches to literal source and back without reading again", async () => {
  const path = "totals.json", text = '{"label":"<b>Orders</b>",}';
  window.nova.call.mockImplementation(async (method) => {
    if (method === "file_locate") return { path, size: text.length, opens: true };
    if (method === "thread_file") return { mime: "text/plain", data: btoa(text) };
  });
  const open = await inlineFile(path);
  await vi.waitFor(() => expect(host.querySelector(".inlineFile .fileNote")?.textContent).toContain("Not valid JSON"));
  expect(action("Source")).toBeDefined();
  expect(host.querySelector(".inlineFile .fileActions")).toBeNull();
  await act(async () => action("Source").click());
  expect(action("Source").getAttribute("aria-pressed")).toBe("true");
  expect(host.querySelector(".fileSource").textContent).toBe(text);
  expect(host.querySelector(".fileSource b")).toBeNull();
  await act(async () => action("Preview").click());
  expect(action("Preview").getAttribute("aria-pressed")).toBe("true");
  expect(host.querySelector(".fileNote").textContent).toContain("Not valid JSON");
  expect(window.nova.call.mock.calls.map(([method]) => method)).toEqual(["file_locate", "thread_file"]);
  expect(open).not.toHaveBeenCalled();
  await act(async () => action("Expand").click());
  expect(open).toHaveBeenCalledWith({ tool: "Preview", path, name: path, thread: "7" });
});

test("more image blocks read from the host only when requested", async () => {
  const blocks = Array.from({ length: 55 }, (_, i) => ({ kind: "image", data: { path: "figure-" + i + ".png" } }));
  const reads = [];
  window.nova.call.mockImplementation(async (method, params) => {
    if (method === "artifact") return JSON.stringify({ blocks });
    if (method === "thread_file") reads.push(params);
    return { mime: "image/png", data: "AA==" };
  });
  await previews("Gallery");
  expect(reads).toHaveLength(8);
  const buttons = host.querySelectorAll(".blockPage button");
  expect(buttons).toHaveLength(42);
  await act(async () => buttons[0].click());
  expect(reads).toHaveLength(9);
  expect(reads.at(-1)).toEqual({ thread: "7", path: "figure-8.png" });
});

test("live paragraphs stay separate before the first detail read", async () => {
  await act(async () => root.render(<Transcript thread="7" messages={[]} working artifacts={[]} open={vi.fn()}
    live="Checking.Done." breaks={[9]} />));
  expect([...host.querySelectorAll("article")].map(a => a.textContent)).toEqual(["Checking.", "Done."]);
  expect(host.querySelector("article.streaming").textContent).toBe("Done.");
});

test("declared narration stays out of the open before the first detail read", async () => {
  await act(async () => root.render(<Transcript thread="7" messages={[]} working artifacts={[]} open={vi.fn()}
    live="Checking.Done." breaks={[9]} phases={["commentary", "final_answer"]} />));
  expect([...host.querySelectorAll("article")].map(a => a.textContent)).toEqual(["Done."]);
  expect(host.querySelector("article.streaming").textContent).toBe("Done.");
});

test("only the last turn draws again while the composer and stream change", async () => {
  const render = thread(30);
  await render("first");
  expect(host.querySelectorAll("section")).toHaveLength(30);
  expect(draws).toHaveBeenCalledWith("Prompt 0");
  draws.mockClear();
  await render("first");
  await render("first delta");
  expect(draws).toHaveBeenCalledWith("first delta");
  expect(draws.mock.calls.flat().filter((s) => s.startsWith("Prompt ") && s !== "Prompt 29")).toEqual([]);
});

test("a hundred turns keep a bounded window and the same live DOM at either end", async () => {
  const render = thread(100);
  await render("anchor\n\nnext");
  const pane = host.querySelector(".transcript");
  const article = pane.querySelector(".streaming");
  expect(article).toBeTruthy();
  for (const offset of [0, 8000, 0]) {
    await act(async () => {
      pane.scrollTop = offset;
      pane.dispatchEvent(new Event("scroll"));
    });
    await render("anchor\n\nnext " + offset);
    expect(pane.querySelectorAll("section").length).toBeGreaterThan(1);
    expect(pane.querySelectorAll("section").length).toBeLessThan(25);
    expect(pane.querySelector(".prompt").textContent === "Prompt 0").toBe(offset === 0);
    expect(Array.from(pane.querySelectorAll("section .prompt")).at(-1).textContent).toBe("Prompt 99");
    expect(pane.querySelector(".streaming")).toBe(article);
  }
});

const tables = "## First\n\n| Item | Cost |\n|---|---|\n| Pencils | 3 |\n\n## Second\n\n| Item | Cost |\n|---|---|\n| Ink | 2 |";

// Changed contract: the report stayed in the open because of its shape (tables and a list). Shape no longer decides; the
// phase the agent declares does, so the report is declared a partial answer (Codex marks stable answer text that more
// work follows that way) and the sign-off a final one. What this spec guards is unchanged: the answer keeps its place,
// its node and the person's selection across later commands, settling and the next prompt.
test("a report keeps its place and selection across commands, a short final reply and another prompt", async () => {
  let id = 0;
  const row = event => ({ id: ++id, role: "assistant", kind: event.type, body: JSON.stringify(event), created_at: id * 1000 });
  const say = (delta, phase) => row({ type: "text", delta, phase });
  const command = (target, status = "done") => row({ type: "step", kind: "term", label: "Ran", target, status });
  const messages = [
    { id: ++id, role: "user", kind: "text", body: "Compare costs", created_at: 0 },
    row({ type: "thinking", text: "Decide what to check" }),
    command("list"), command("prices"),
    say(tables + "\n\n1. Order pencils\n2. Order ink", "partial_answer"),
  ];
  const draw = working => act(async () => root.render(
    <Transcript messages={[...messages]} working={working} live="" artifacts={[]} open={vi.fn()} />));
  await draw(true);
  await act(() => vi.dynamicImportSettled());
  const report = host.querySelector("article");
  const cell = report.querySelectorAll("table")[1].querySelector("td").firstChild;
  const selection = window.getSelection();
  selection.setBaseAndExtent(cell, 0, cell, 3);
  const check = () => {
    expect(host.querySelector("article")).toBe(report);
    expect(report.closest(".steps")).toBeNull();
    expect(report.querySelectorAll("li")).toHaveLength(2);
    expect(selection.toString()).toBe("Ink");
    expect(selection.anchorNode).toBe(cell);
    expect(host.querySelectorAll("table")).toHaveLength(2);
  };
  messages.push(command("quote"), command("tax"), command("save", "running"));
  await draw(true);
  check();
  expect(host.querySelector(".working")).toBeNull();
  expect(host.querySelector(".waitingOn").textContent).toContain("save");
  expect(host.querySelectorAll(".stack")).toHaveLength(2);
  expect(host.querySelector(".thought button").getAttribute("aria-expanded")).toBe("false");
  messages.pop();
  messages.push(command("save"), say("Saved.", "final_answer"));
  await draw(false);
  check();
  const head = host.querySelector(".steps .head");
  expect(head.textContent).toMatch(/^Worked for/);
  expect(host.querySelectorAll(".steps .head")).toHaveLength(1);
  expect(head.getAttribute("aria-expanded")).toBe("false");
  expect(host.textContent).not.toContain("Decide what to check");
  expect(host.textContent).not.toContain("Ran 3 commands");
  act(() => head.click());
  check();
  const [first, second] = host.querySelectorAll(".stack button");
  expect(first.textContent).toBe("Ran 2 commands");
  expect(second.textContent).toBe("Ran 3 commands");
  expect(first.compareDocumentPosition(report) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(report.compareDocumentPosition(second) & Node.DOCUMENT_POSITION_FOLLOWING).toBeTruthy();
  expect(second.getAttribute("aria-expanded")).toBe("false");
  act(() => second.click());
  expect(first.getAttribute("aria-expanded")).toBe("false");
  expect([...host.querySelectorAll(".stack .what")].map(el => el.textContent)).toEqual(["quote", "tax", "save"]);
  expect(host.querySelectorAll("article")).toHaveLength(2);
  expect(host.querySelectorAll("article")[1].textContent).toBe("Saved.");
  messages.push({ id: ++id, role: "user", kind: "text", body: "Check again", created_at: id * 1000 }, command("recheck", "running"));
  await draw(true);
  check();
  expect(host.querySelectorAll("section[data-turn]")[1].querySelector(".waitingOn").textContent).toContain("recheck");
  selection.removeAllRanges();
});

test.each([false, true])("a table selection survives the transcript folding commentary (file preview: %s)", async (preview) => {
  const row = (id, event) => ({ id, role: "assistant", kind: event.type, body: JSON.stringify(event), created_at: id * 1000 });
  const commentary = "Checking prices.";
  const messages = [
    { id: 1, role: "user", kind: "text", body: "Compare costs", created_at: 0 },
    ...(preview ? [row(2, { type: "widget", kind: "file", data: { path: "prices.json" } })] : []),
    row(3, { type: "text", delta: commentary }),
    row(4, { type: "step", label: "Ran", target: "cat prices.json" }),
  ];
  window.nova.call.mockResolvedValue({ path: "prices.json", size: 10_000_000, opens: true });
  const props = { thread: "7", changes: [], artifacts: [], open: vi.fn() };
  await act(async () => root.render(<Transcript {...props} messages={messages} working live={commentary + tables} />));
  await act(() => vi.dynamicImportSettled());
  if (preview) expect(host.querySelector(".inlineFile + article").textContent).toBe(commentary);
  const answer = host.querySelector("article.streaming");
  const cell = answer.querySelectorAll("table")[1].querySelector("td").firstChild;
  const selection = window.getSelection();
  selection.setBaseAndExtent(cell, 0, cell, 3);
  expect(selection.toString()).toBe("Ink");

  const done = [...messages, row(5, { type: "text", delta: tables })];
  await act(async () => root.render(<Transcript {...props} messages={done} working={false} live="" />));
  expect(host.querySelector(".steps .head").getAttribute("aria-expanded")).toBe("false");
  expect(host.textContent).not.toContain(commentary);
  expect.soft(host.querySelector(".mdTables").closest("article") === answer).toBe(true);
  expect.soft(selection.toString()).toBe("Ink");
  expect(selection.anchorNode).toBe(cell);
  selection.removeAllRanges();
});

test.each([
  [0, "enci", ""], [0, "enci", "\n\nSummary"], [2, "Ink", ""], [2, "Ink", "\n\nSummary"],
])("a selection in cell %i survives the second table settling (%s before %j)", async (index, selected, suffix) => {
  const render = (text, streaming) => act(async () => root.render(<Reply text={text} streaming={streaming} inline />));
  await render(tables, true);
  expect(host.querySelector(".mdTables")).toBeNull();
  const cell = host.querySelectorAll("td")[index].firstChild;
  const range = document.createRange();
  const start = cell.textContent.indexOf(selected);
  range.setStart(cell, start);
  range.setEnd(cell, start + selected.length);
  const selection = window.getSelection();
  selection.removeAllRanges();
  selection.addRange(range);
  expect(selection.toString()).toBe(selected);
  if (suffix) {
    await render(tables + suffix, true);
    expect(selection.toString()).toBe(selected);
  }
  await render(tables + suffix, false);
  expect(selection.toString()).toBe(selected);
  expect(selection.anchorNode).toBe(cell);
  selection.removeAllRanges();
  expect(host.querySelectorAll(".mdTables > section > table")).toHaveLength(2);
});

test("a selection in cell two survives partial rows, then a table too long to group", async () => {
  const first = "## First\n\n| Item | Cost |\n|---|---|\n| Pencils | 3 |";
  const text = first + "\n\n## Second\n\n| Item | Cost |\n|---|---|\n| Ink | 2 |";
  const render = (suffix, streaming) => act(async () => root.render(<Reply text={text + suffix} streaming={streaming} inline />));
  await render("", true);
  const cell = host.querySelectorAll("td")[2].firstChild;
  const selection = window.getSelection();
  // A text node has no child nodes to select. Check a real nonempty range before streaming.
  const range = document.createRange();
  range.setStart(cell, 0);
  range.setEnd(cell, 3);
  selection.removeAllRanges();
  selection.addRange(range);
  expect(selection.toString()).toBe("Ink");
  for (const suffix of ["\nPaper", "\nPaper | 4", "\nPaper | 4".repeat(12)]) {
    await render(suffix, true);
    expect(selection.toString()).toBe("Ink");
    expect(selection.anchorNode).toBe(cell);
  }
  await render("\nPaper | 4".repeat(12), false);
  expect(selection.toString()).toBe("Ink");
  expect(host.querySelector(".mdTables")).toBeNull();
  selection.removeAllRanges();
});

test("a selection in a settled heading survives the table delimiter arriving", async () => {
  const first = "## First\n\n| Item | Count |\n|---|---|\n| Pencils | 2 |";
  const text = first + "\n\n## Second\n\n| Item | Cost |";
  const render = (suffix, streaming) => act(async () => root.render(<Reply text={text + suffix} streaming={streaming} inline />));
  await render("", true);
  const heading = host.querySelectorAll("h2")[1];
  const selection = window.getSelection();
  selection.selectAllChildren(heading);
  expect(selection.toString()).toBe("Second");
  await render("\n|---|---|", true);
  expect(selection.toString()).toBe("Second");
  await render("\n|---|---|\n| Ink | 5 |", false);
  expect(host.querySelectorAll(".mdTables h2")[1]).toBe(heading);
  expect(selection.toString()).toBe("Second");
  selection.removeAllRanges();
});

test("a streaming parser agrees with a fresh split at every partial line and after edits", () => {
  const parse = createBlockParser();
  const text = "# Head\n\nFirst\n\n- item\n\n1. next\n\n> quote\n\n| A | B |\n|---|---|\n|a|b|\n\n" +
    "```ts\n<a>\n\n[ref]: url\n```\n\n~~~\n\ncode\n~~~\n\nEnd";
  for (const source of [text, text + "\n\n[ref]: here", text + "\n\n<div>", "[a\n\nb]: url", "x\n\ny", "x\n\n- y", ""]) {
    for (let n = 0; n <= source.length; n++) {
      const partial = source.slice(0, n);
      expect(parse(partial)).toEqual(blocks(partial));
    }
  }
});

// Deliver the scroll queued by a bottom write after layout changes, before ResizeObserver.
test.each(["shorter pane", "longer reply"])("a queued scroll keeps following a %s", async (change) => {
  let resize;
  vi.stubGlobal("ResizeObserver", class {
    constructor(callback) { this.callback = callback; }
    observe(el) { if (el.classList.contains("transcript")) resize = this.callback; }
    disconnect() {}
  });
  await thread(2)("reply");
  const pane = host.querySelector(".transcript");
  expect(pane.scrollTop).toBe(15360);
  if (change === "shorter pane") vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(440);
  else vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(16200);
  pane.dispatchEvent(new Event("scroll"));
  resize();
  expect(pane.scrollTop).toBe(15560);

  pane.scrollTop -= 64;
  pane.dispatchEvent(new Event("scroll"));
  resize();
  expect(pane.scrollTop).toBe(15496);
  pane.scrollTop++;
  pane.dispatchEvent(new Event("scroll"));
  resize();
  expect(pane.scrollTop).toBe(15560);
});

test("a scroll clamped between the live reply and the question still follows the new bottom", async () => {
  const height = vi.spyOn(Element.prototype, "scrollHeight", "get").mockReturnValue(691);
  const viewport = vi.spyOn(Element.prototype, "clientHeight", "get").mockReturnValue(528);
  const props = { messages: [{ id: 1, role: "user", body: "NARRATE ASK", created_at: 1 }],
    changes: [], artifacts: [], open: vi.fn() };
  await act(async () => root.render(<Transcript {...props} working live="Running the tests" />));
  const pane = host.querySelector(".transcript");
  expect(pane.scrollTop).toBe(163);
  // The live block folds before the question and files appear in the same frame.
  height.mockReturnValue(648);
  pane.scrollTop = 163;
  expect(pane.scrollTop).toBe(120);
  height.mockReturnValue(826);
  viewport.mockReturnValue(320);
  await act(async () => root.render(<Transcript {...props} working={false} live="" />));
  pane.dispatchEvent(new Event("scroll"));
  expect(pane.scrollTop).toBe(506);
});

test("a question re-pins a clamped pane even when the observer sees no net resize", async () => {
  const props = { messages: [{ id: 1, role: "user", body: "NARRATE ASK", created_at: 1 }],
    live: "", changes: [], artifacts: [], open: vi.fn() };
  const render = (working) => act(async () => root.render(<Transcript {...props} working={working} />));
  await render(true);
  const pane = host.querySelector(".transcript");
  pane.dispatchEvent(new Event("scroll"));
  // Chromium clamps the offset during an intermediate layout. Its scroll event is still queued.
  pane.scrollTop = 32;
  await render(false);
  pane.dispatchEvent(new Event("scroll"));
  expect(pane.scrollTop).toBe(pane.scrollHeight - pane.clientHeight);

  pane.scrollTop = 32;
  pane.dispatchEvent(new Event("scroll"));
  await render(true);
  await render(false);
  expect(pane.scrollTop).toBe(32);
});

test("only a selection inside the transcript suspends following", async () => {
  const outside = document.body.appendChild(document.createElement("span"));
  outside.textContent = "other text";
  const selection = window.getSelection();
  const messages = [{ id: 1, role: "user", body: "Prompt", created_at: 1 }];
  const render = (working) => act(async () => root.render(<Transcript messages={messages} working={working}
    live="" changes={[]} artifacts={[]} open={vi.fn()} />));
  try {
    selection.selectAllChildren(outside);
    expect(selection.isCollapsed).toBe(false);
    await render(true);
    const pane = host.querySelector(".transcript");
    expect(pane.scrollTop).toBe(15360);
    selection.selectAllChildren(pane.querySelector(".prompt"));
    expect(selection.isCollapsed).toBe(false);
    pane.scrollTop = 100;
    await render(false);
    expect(pane.scrollTop).toBe(100);
    selection.removeAllRanges();
    vi.spyOn(window, "getSelection").mockReturnValueOnce(null);
    await render(true);
    expect(pane.scrollTop).toBe(15360);
  } finally {
    selection.removeAllRanges();
    outside.remove();
  }
});

test.each([false, true])("a cached thread stays put until a new prompt is sent (restored: %s)", async (restored) => {
  const position = { id: 1, offset: 120 };
  const props = { position, working: true, changes: [], artifacts: [], open: vi.fn() };
  const prompt = (id) => ({ id, role: "user", body: "Prompt " + id, created_at: id });
  const render = (messages, live) => act(async () => root.render(<Transcript {...props} messages={messages} live={live} />));
  vi.spyOn(Element.prototype, "getBoundingClientRect").mockImplementation(function () {
    return { top: this.dataset.turn ? -this.closest(".transcript").scrollTop : 0 };
  });
  await render([prompt(1), prompt(2)], "reply");
  const pane = host.querySelector(".transcript");
  expect(pane.scrollTop).toBe(120);
  if (restored) await new Promise(requestAnimationFrame);
  await render([prompt(1), prompt(2)], "reply continues");
  expect(pane.scrollTop).toBe(120);
  await render([prompt(1), prompt(2), prompt(3)], "");
  await new Promise(requestAnimationFrame);
  expect(pane.scrollTop).toBe(pane.scrollHeight - pane.clientHeight);
});

test("a shared coding thread stays put for a guest prompt and follows the next local send", async () => {
  const props = { working: true, changes: [], artifacts: [], open: vi.fn(), live: "" };
  const prompt = (id, author) => ({ id, role: "user", body: "Prompt " + id, created_at: id, author });
  const render = (...messages) => act(async () => root.render(<Transcript {...props} messages={messages} />));
  await render(prompt(1));
  const pane = host.querySelector(".transcript");
  pane.scrollTop = 100;
  pane.dispatchEvent(new Event("scroll"));
  await render(prompt(1), prompt(2, "Guest"));
  expect(pane.scrollTop).toBe(100);
  await render(prompt(1), prompt(2, "Guest"), prompt(3));
  expect(pane.scrollTop).toBe(pane.scrollHeight - pane.clientHeight);
});

test("a room follows our send but leaves a reader in place for a peer's prompt", async () => {
  const props = { conversation: { members: [], pilots: [] }, working: true, changes: [], artifacts: [], open: vi.fn(), live: "" };
  const messages = [1, 2].map((id) => ({ id, role: "user", body: "Prompt " + id, created_at: id }));
  await act(async () => root.render(<Transcript {...props} messages={messages.slice(0, 1)} />));
  const pane = host.querySelector(".transcript");
  pane.scrollTop = 100;
  pane.dispatchEvent(new Event("scroll"));
  await act(async () => root.render(<Transcript {...props} messages={messages} />));
  expect(pane.scrollTop).toBe(100);
  await act(async () => root.render(<Transcript {...props} messages={messages} sent={Date.now()} />));
  expect(pane.scrollTop).toBe(pane.scrollHeight - pane.clientHeight);
});

test("measuring history keeps the end pinned before the browser delivers scroll events", async () => {
  // The live turn fills a screen. History starts at its estimated size, then the row refs measure it.
  vi.spyOn(Element.prototype, "scrollHeight", "get").mockImplementation(function () {
    const height = this.querySelector(".longList > div")?.style.height;
    return (parseFloat(height) || 0) + 640;
  });
  await thread(100)("first");
  const pane = host.querySelector(".transcript");
  expect(pane.scrollTop).toBeGreaterThan(0);
  expect(pane.scrollTop).toBe(pane.scrollHeight - pane.clientHeight);
});

// A live turn keeps its work in view while the agent talks between steps: commentary streaming after a step used to
// fold the whole run to "Worked for" until the next step began. Only a finished turn folds, and its last words show once.
test("a live turn keeps its steps and words open while it talks, and folds once to Worked for with the reply shown once", async () => {
  let id = 0;
  const said = (delta) => ({ id: ++id, role: "assistant", kind: "text", body: JSON.stringify({ type: "text", delta }), created_at: id * 1000 });
  const step = (label, target) => ({ id: ++id, role: "assistant", kind: "step", body: JSON.stringify({ type: "step", label, target }), created_at: id * 1000 });
  const messages = [
    { id: ++id, role: "user", kind: "text", body: "Fix the build", created_at: 0 },
    said("Looking at the failing test first."),
    step("Read", "src/build.rs"),
    step("Read", "src/main.rs"),
    step("Ran", "cargo test"),
    said("The test expects the old name. Renaming it now."),
  ];
  const props = { changes: [], artifacts: [], open: vi.fn(), live: "" };
  await act(async () => root.render(<Transcript {...props} messages={messages} working />));
  const run = host.querySelector(".steps");
  expect(run.classList.contains("live")).toBe(true);
  expect(run.textContent).not.toMatch(/Worked for/);
  expect(run.textContent).toMatch(/Looking at the failing test first\./);
  expect(run.textContent).toMatch(/Read 2 files/);
  expect(run.textContent).toMatch(/cargo test/);
  expect(run.querySelector(".now")).toBeNull();
  expect(host.querySelector(".working")?.textContent).toMatch(/Writing/);
  // Words still streaming, not yet stored after the step: the line under them says Writing, not the step's verb.
  await act(async () => root.render(<Transcript {...props} messages={messages.slice(0, -1)} live="The test expects" working />));
  expect(host.querySelector(".steps.live .now")).toBeNull();
  expect(host.querySelector(".working")?.textContent).toMatch(/^Writing/);
  const done = [...messages, step("Edited", "src/build.rs"), said("Renamed it; the build is green.")];
  await act(async () => root.render(<Transcript {...props} messages={done} working={false} />));
  const folded = host.querySelector(".steps");
  expect(folded.classList.contains("live")).toBe(false);
  expect(folded.querySelector(".head").textContent).toMatch(/^Worked for/);
  expect(folded.querySelector(".head").getAttribute("aria-expanded")).toBe("false");
  expect(host.textContent.split("Renamed it; the build is green.").length - 1).toBe(1);
  expect(host.textContent).not.toMatch(/Looking at the failing test first/);
  expect(host.querySelector(".working")).toBeNull();
});

test("an expanded prompt stays expanded when the next turn begins", async () => {
  const messages = [{ id: 1, role: "user", body: "long prompt ".repeat(80), created_at: 0 }];
  const props = { working: true, changes: [], artifacts: [], open: vi.fn(), live: "reply" };
  await act(async () => root.render(<Transcript {...props} messages={messages} />));
  act(() => host.querySelector(".prompt button").click());
  const prompt = host.querySelector(".prompt");
  expect(prompt.dataset.fold).toBe("open");
  const next = { id: 2, role: "user", body: "next", created_at: 1 };
  await act(async () => root.render(<Transcript {...props} messages={[...messages, next]} />));
  expect(host.querySelector(".prompt")).toBe(prompt);
  expect(prompt.dataset.fold).toBe("open");
});

test("a review falls back to a visible reviewer and never sends a hidden suggestion", async () => {
  const providers = ["claude", "codex"].map(id => ({
    id, name: id, models: [{ id: "default", name: id + " model", efforts: [] }],
  }));
  const review = { state: "idle", findings: [], reviewers: ["claude", "codex"], suggested: { provider: "claude", model: "hidden" } };
  window.nova.call.mockImplementation(async method => method === "models" ? { providers, configured: providers.map(p => p.id) } : review);
  const render = hidden => act(async () => root.render(<ReviewPanel thread="17" open={vi.fn()} prefs={{ hidden }} />));
  await render(["claude"]);
  expect(host.querySelector(".reviewBar .model").textContent).toContain("codex");
  await act(async () => host.querySelector(".reviewBar .sq").click());
  expect(window.nova.call).toHaveBeenCalledWith("code_review.start", { thread: "17", provider: "codex", model: "default" });
  await render(["claude", "codex"]);
  expect(host.querySelector(".reviewBar .model").textContent).toContain("No reviewer");
  expect(host.querySelector(".reviewBar .sq").disabled).toBe(true);
});

test("Review again waits for the thread's turn", async () => {
  const providers = [{ id: "claude", name: "Claude", models: [{ id: "default", name: "Default", efforts: [] }] }];
  const review = { state: "done", findings: [], reviewers: ["claude"], suggested: { provider: "claude" } };
  window.nova.call.mockImplementation(async method => method === "models" ? { providers, configured: providers.map(p => p.id) } : review);
  for (const working of [true, false]) {
    await act(async () => root.render(<ReviewPanel thread="17" open={vi.fn()} prefs={{}} working={working} />));
    expect(host.querySelector(".reviewBar .sq").disabled).toBe(working);
  }
});

test("an offline review keeps the findings visible and stops offering actions", async () => {
  const listen = vi.spyOn(window.nova, "listen");
  const providers = [{ id: "claude", name: "Claude", models: [{ id: "default", name: "Default", efforts: [] }] }];
  const finding = { id: "f1", severity: "P1", status: "open", title: "Wrong total", why: "Double discount", file: "src/cart.rs", start: 1, end: 1 };
  const review = { state: "done", findings: [finding], reviewers: ["claude"], suggested: { provider: "claude" } };
  window.nova.call.mockImplementation(async method => method === "models" ? { providers, configured: providers.map(p => p.id) } : review);
  await act(async () => root.render(<ReviewPanel thread="17" open={vi.fn()} prefs={{}} />));
  await act(async () => host.querySelector(".finding input").click());
  expect(host.querySelectorAll(".review button:enabled").length).toBeGreaterThan(3);
  await act(async () => listen.mock.calls.forEach(([notify]) => notify({ topic: "offline" })));
  expect(host.querySelector(".finding").textContent).toContain("Wrong total");
  expect(host.querySelectorAll(".review button:enabled, .review input:enabled")).toHaveLength(0);
  expect(host.querySelector('[role="alert"]').textContent).toMatch(/^Engine disconnected\. Restart \S+ to review changes\.$/);
});

test.each(["Address these review comments:", "Review comments to address, each with where it points, who wrote it and what they said:"])("only a PR watch turn folds its full instructions behind an auto-fix chip", async (heading) => {
  const body = "These checks failed, each with its page:\n```text\nunit tests\nhttps://example.test/job\n```\n" +
    "\n" + heading + "\n```text\nat: cart.ts:3\nfrom: reviewer\n\nFix the total\n```\n";
  const draw = author => act(async () => root.render(<Transcript
    messages={[{ id: 1, role: "user", author, kind: "text", body, created_at: 1 }]}
    thread="7" working={false} live="" changes={[]} artifacts={[]} open={vi.fn()} />));
  await draw(undefined);
  expect(host.querySelector(".promptText").textContent).toBe(body);
  await draw("PR watch");
  expect(host.querySelector(".prompt")).toBeNull();
  expect(host.textContent).toContain("Auto-fix sent");
  expect(host.textContent).toContain("unit tests + 1 comment");
  expect(host.textContent).not.toContain("Fix the total");
  const toggle = [...host.querySelectorAll("button")].find(b => b.textContent.includes("Show more"));
  await act(async () => toggle.click());
  expect(host.querySelector("pre").textContent).toBe(body);
  await act(async () => toggle.click());
  expect(host.textContent).not.toContain("Fix the total");
});
test.each(["", "gone.html", "live.html"])("HTML chip previews the resolved page for path %s", async path => {
  const stored = path !== "live.html";
  window.nova.platform = "win32";
  window.nova.outputAction = vi.fn(async () => stored ? { stored } : { path });
  const html = "<h1>Benchmark</h1>";
  window.nova.call.mockImplementation(async method => {
    if (method === "output_file") return { opens: false, stored, path: stored ? "Site benchmark.html" : path };
    if (method === "artifact") return stored ? html : "Old version";
    if (method === "thread_file") return { mime: "text/html", data: btoa(html) };
    throw Error(method);
  });
  const open = vi.fn();
  const messages = [{ id: 1, role: "user", kind: "text", created_at: 1, body: "Compare" }];
  const artifacts = [{ id: 9, turn_id: 1, title: "Site benchmark", kind: "html", language: "html", path }];
  await act(async () => root.render(<Transcript messages={messages} thread="7" working={false}
    live="" changes={[]} artifacts={artifacts} open={open} />));
  const menu = () => act(async () => host.querySelector('.artifactChipGroup [aria-haspopup="menu"]').click());
  await menu();
  if (stored) expect(document.querySelector(".outputMenu").textContent).toContain("Saved copy");
  else expect(document.querySelector(".outputMenu").textContent).not.toContain("Saved copy");
  expect(document.querySelector('.outputMenu [aria-label="Open With"]:enabled')).toBeNull();
  // product-copy: begin
  await act(async () => document.querySelector('[aria-label="Open in Nova"]').click());
  // product-copy: end
  await act(() => vi.dynamicImportSettled());
  expect(open).toHaveBeenCalledWith(expect.objectContaining({ tool: "Browser", html }));
  expect(window.nova.outputAction).not.toHaveBeenCalled();
  await menu();
  await act(async () => document.querySelector('[aria-label="Quick Look"]').click());
  await act(() => vi.dynamicImportSettled());
  expect(window.nova.outputAction).toHaveBeenCalledWith({ thread: "7", artifact_id: 9 }, "look", undefined);
  await vi.waitFor(() => expect(host.querySelector(".inlineFile iframe")?.srcdoc).toContain(html));
  if (stored) expect(window.nova.call).toHaveBeenCalledWith("artifact", { thread: "7", id: 9 });
  else {
    expect(window.nova.call).toHaveBeenCalledWith("thread_file", { thread: "7", path });
    const fresh = Promise.withResolvers();
    await menu();
    window.nova.call.mockReturnValueOnce(fresh.promise);
    await act(async () => document.querySelector('[aria-label="Quick Look"]').click());
    expect.soft(host.querySelector(".inlineFile iframe")).toBeNull();
    expect.soft(action("Expand").disabled).toBe(true);
    await act(async () => fresh.resolve({ mime: "text/html", data: btoa("<h1>Updated</h1>") }));
    await vi.waitFor(() => expect(host.querySelector(".inlineFile iframe")?.srcdoc).toContain("Updated"));
  }
  delete window.nova.outputAction;
  delete window.nova.platform;
});

test.each(["darwin", "win32"])("output menu on %s uses the card identity and keyboard kit", async platform => {
  window.nova.platform = platform;
  window.nova.outputAction = vi.fn(async (_, action) => action === "apps" ? [{ id: "reader", name: "Reader" }] : undefined);
  window.nova.call.mockImplementation(async method => method === "output_file" ? { opens: true } : '{"ok":true}');
  await previews("Draft");
  const card = host.querySelector(".inlineFile");
  const trigger = card.querySelector('[aria-haspopup="menu"]');
  expect(trigger).toBeTruthy();
  const menu = () => document.querySelector('[role="menu"]');
  const key = key => act(async () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key, bubbles: true })));
  trigger.focus();
  await act(async () => trigger.click());
  expect(window.nova.call.mock.calls.filter(([m]) => m === "output_file")).toEqual([
    ["output_file", { thread: "7", artifact_id: 1 }],
  ]);
  expect(document.activeElement.textContent).toBe("Open");
  expect(menu().textContent).toContain(platform === "darwin" ? "Show in Finder" : "Show in Explorer");
  expect(menu().textContent.includes("Share")).toBe(platform === "darwin");
  await key("ArrowDown");
  expect(document.activeElement.getAttribute("aria-label")).toBe("Open With");
  await key("ArrowRight");
  expect(document.activeElement.textContent).toBe("Reader");
  await key("ArrowLeft");
  expect(document.activeElement.getAttribute("aria-label")).toBe("Open With");
  await key("Escape");
  expect(menu()).toBeNull();
  expect(document.activeElement).toBe(trigger);
  const context = () => act(async () => card.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true })));
  await context();
  await act(async () => document.body.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true })));
  expect(menu()).toBeNull();
  await context();
  await act(async () => menu().querySelector('[aria-label="Copy path"]').click());
  expect(window.nova.outputAction).toHaveBeenCalledWith({ thread: "7", artifact_id: 1 }, "path", undefined);
  expect(menu()).toBeNull();
  delete window.nova.outputAction;
  delete window.nova.platform;
});

test.each(["right-click", "trigger"])("a partial card keeps its position and menu on %s", async opening => {
  const lookup = Promise.withResolvers();
  window.nova.call.mockImplementation(async method => method === "output_file" ? lookup.promise : '{"ok":true}');
  await previews("Draft");
  const pane = host.querySelector(".transcript");
  const card = pane.querySelector(".inlineFile");
  const trigger = card.querySelector('[aria-haspopup="menu"]');
  const menu = () => document.querySelector(".outputMenu");
  // Only the header fits above the bottom of the viewport. Model browser focus scrolling in jsdom.
  pane.scrollTop = 120;
  const top = pane.clientHeight - 24;
  vi.spyOn(card, "getBoundingClientRect").mockReturnValue(new DOMRect(0, top, 320, 160));
  vi.spyOn(trigger, "getBoundingClientRect").mockReturnValue(new DOMRect(296, top, 24, 24));
  const focus = HTMLElement.prototype.focus;
  vi.spyOn(HTMLElement.prototype, "focus").mockImplementation(function (options) {
    if (!options?.preventScroll && (card.contains(this) || this.closest(".outputMenu"))) pane.scrollTop += 136;
    focus.call(this, options);
  });
  await act(async () => {
    if (opening === "right-click") {
      card.dispatchEvent(new MouseEvent("contextmenu", { bubbles: true, clientX: 16, clientY: top + 10 }));
    } else {
      if (trigger.dispatchEvent(new MouseEvent("mousedown", { bubbles: true, cancelable: true }))) trigger.focus();
      trigger.click();
    }
  });
  expect(menu().textContent).toContain("Checking file…");
  expect(pane.scrollTop).toBe(120);
  // The scroll that exposed the card can be delivered after the menu has opened.
  await act(async () => pane.dispatchEvent(new Event("scroll")));
  await act(async () => lookup.resolve({ opens: true }));
  expect(menu()?.querySelector('[aria-label="Copy file"]')?.disabled).toBe(false);
  expect(pane.scrollTop).toBe(120);
  await act(async () => pane.dispatchEvent(new Event("scroll")));
  expect(menu()).toBeTruthy();
  await act(async () => pane.dispatchEvent(opening === "trigger"
    ? new WheelEvent("wheel", { bubbles: true, deltaY: 60 })
    : new Event("touchmove", { bubbles: true })));
  expect(menu()).toBeNull();
  await act(async () => trigger.click());
  await act(async () => pane.dispatchEvent(new KeyboardEvent("keydown", { bubbles: true, key: "PageDown" })));
  expect(menu()).toBeNull();
});

test("dismissing Open With while handlers load cancels the chooser", async () => {
  const handlers = Promise.withResolvers();
  window.nova.outputAction = vi.fn(() => handlers.promise);
  window.nova.call.mockImplementation(async method => method === "output_file" ? { opens: true } : '{"ok":true}');
  await previews("Draft");
  await act(async () => host.querySelector('.inlineFile [aria-haspopup="menu"]').click());
  await act(async () => document.querySelector('[aria-label="Open With"]').click());
  expect(document.querySelector('[aria-label="Open With"]').getAttribute("aria-busy")).toBe("true");
  expect(document.querySelector('[aria-label="Open With"]').textContent).toBe("Loading apps…");
  await act(async () => document.body.dispatchEvent(new MouseEvent("pointerdown", { bubbles: true })));
  await act(async () => handlers.resolve([]));
  expect(window.nova.outputAction).toHaveBeenCalledTimes(1);
  delete window.nova.outputAction;
});

test.each([
  ["File not found", "File not found"], ["another computer", "On another computer"], ["script", ""],
  ["Stored output is incomplete", "Saved copy is incomplete"], ["That holds secrets", "Protected file"],
])("the output menu disables unavailable actions for %s", async (problem, message) => {
  window.nova.outputAction = vi.fn();
  window.nova.call.mockImplementation(async method => {
    if (method !== "output_file") return '{"ok":true}';
    if (problem === "script") return { opens: false };
    throw Error(problem);
  });
  await previews("Draft");
  await act(async () => host.querySelector('.inlineFile [aria-haspopup="menu"]').click());
  const menu = document.querySelector('[role="menu"]');
  if (message) {
    expect(menu.querySelector(".menu-h").textContent).toBe(message);
    expect(menu.querySelectorAll("button:enabled")).toHaveLength(0);
  } else {
    expect(menu.querySelector('[aria-label="Copy file"]').disabled).toBe(false);
  }
  const item = menu.querySelector('[aria-label="Open With"]');
  expect(item.disabled).toBe(true);
  await act(async () => item.dispatchEvent(new KeyboardEvent("keydown", { key: "ArrowRight", bubbles: true })));
  expect(window.nova.outputAction).not.toHaveBeenCalled();
  await act(async () => document.activeElement.dispatchEvent(new KeyboardEvent("keydown", { key: "Escape", bubbles: true })));
  expect(document.querySelector('[role="menu"]')).toBeNull();
  delete window.nova.outputAction;
});

test("Cancel stops a queued review without opening a side thread", async () => {
  const review = { state: "running", findings: [], reviewers: ["claude"], reviewer: { provider: "claude" } };
  window.nova.call.mockImplementation(async method => method === "models" ? { providers: [], configured: [] } : review);
  const open = vi.fn();
  await act(async () => root.render(<ReviewPanel thread="17" open={open} prefs={{}} />));
  const cancel = host.querySelector(".reviewState button");
  expect(cancel?.textContent).toBe("Cancel");
  await act(async () => cancel.click());
  expect(window.nova.call).toHaveBeenCalledWith("code_review.cancel", { thread: "17" });
  expect(open).not.toHaveBeenCalled();
});

test("Cancel is available while the review snapshot is still being read", async () => {
  const providers = [{ id: "claude", name: "Claude", models: [{ id: "default", name: "Default", efforts: [] }] }];
  const review = { state: "idle", findings: [], reviewers: ["claude"], suggested: { provider: "claude" } };
  let finish;
  const snapshot = new Promise(resolve => { finish = resolve; });
  window.nova.call.mockImplementation(async method =>
    method === "models" ? { providers, configured: providers.map(p => p.id) } : method === "code_review.start" ? snapshot : review);
  await act(async () => root.render(<ReviewPanel thread="17" open={vi.fn()} prefs={{}} />));
  await act(async () => host.querySelector(".reviewBar .sq").click());
  const cancel = host.querySelector(".reviewState button");
  expect(cancel?.disabled).toBe(false);
  await act(async () => cancel.click());
  expect(window.nova.call).toHaveBeenCalledWith("code_review.cancel", { thread: "17" });
  await act(async () => finish(review));
});

// The Review tool opens on its brief and, once done, puts the one next step first: here, fixing what must be fixed.
// Pressing a file's tile shows only that file's findings until it is pressed again or Show all.
test("the review map narrows the findings to a pressed file, and done offers the must-fix first", async () => {
  const listen = vi.spyOn(window.nova, "listen");
  const providers = [{ id: "claude", name: "Claude", models: [{ id: "default", name: "Default", efforts: [] }] }];
  const at = (id, severity, file) => ({ id, severity, status: "open", title: "Title " + id, why: "Why", file, start: 2, end: 2, round: 1 });
  const findings = [at("f1", "P1", "src/a.ts"), at("f2", "P2", "src/b.ts"), at("f3", "P1", "src/b.ts")];
  let review = { state: "idle", findings: [], reviewers: ["claude"], suggested: { provider: "claude" } };
  window.nova.call.mockImplementation(async method => method === "models" ? { providers, configured: ["claude"] } : review);
  const changes = [{ name: "src/a.ts", add: 4, del: 1 }, { name: "src/b.ts", add: 9, del: 0 }];
  const project = { name: "Studio", branch: "page-titles", mark: { pattern: "diamond", tone: "--mark-rose" } };
  const render = () => act(async () => root.render(<ReviewPanel thread="17" open={vi.fn()} prefs={{}} changes={changes} project={project} />));
  await render();
  const brief = host.querySelector(".reviewBrief");
  expect(brief.textContent).toContain("It changes nothing until you say so.");
  expect([...brief.querySelectorAll("dt")].map(d => d.textContent)).toEqual(["Scope", "Checks", "Pilot", "Time"]);
  expect([...host.querySelectorAll(".review .sq.solid")].map(b => b.textContent)).toEqual(["Start review"]);
  expect(host.querySelector(".review").className).toMatch(/^review color\d$/);
  expect(host.querySelectorAll(".projectMark")).toHaveLength(1);
  review = { ...review, state: "done", round: 1, findings, scope: "2 files changed, +13 -1 against main" };
  await act(async () => listen.mock.calls.forEach(([notify]) => notify({ topic: "review://changed", payload: { thread: "17" } })));
  expect(host.querySelector(".reviewSay").textContent).toBe("2 must fix, 1 worth a look.");
  expect([...host.querySelectorAll(".review .sq.solid")].map(b => b.textContent)).toEqual(["Fix the 2 must-fix"]);
  const titles = () => [...host.querySelectorAll(".finding b")].map(b => b.textContent);
  expect(titles()).toEqual(["Title f1", "Title f3", "Title f2"]);
  const tile = () => host.querySelector('.mapTile[aria-label^="src/b.ts"]');
  await act(async () => tile().click());
  expect(tile().getAttribute("aria-pressed")).toBe("true");
  expect(titles()).toEqual(["Title f3", "Title f2"]);
  expect(host.querySelector(".reviewFilter").textContent).toContain("2 findings");
  await act(async () => tile().click());
  expect(titles()).toEqual(["Title f1", "Title f3", "Title f2"]);
  await act(async () => tile().click());
  await act(async () => action("Show all").click());
  expect(titles()).toHaveLength(3);
  await act(async () => action("Fix the 2 must-fix").click());
  expect(window.nova.call).toHaveBeenCalledWith("code_review.fix", { thread: "17", ids: ["f1", "f3"] });
});

// A stop keeps every finding, says why and offers Retry, the one solid action.
test("a stopped review keeps its findings and offers Retry", async () => {
  const providers = [{ id: "claude", name: "Claude", models: [{ id: "default", name: "Default", efforts: [] }] }];
  const finding = { id: "f1", severity: "P3", status: "open", title: "Thin test", why: "Why", file: "src/a.ts", start: 1, end: 1, round: 1 };
  const review = { state: "failed", error: "The review did not finish, so it gave no findings.", findings: [finding], reviewers: ["claude"], suggested: { provider: "claude" } };
  window.nova.call.mockImplementation(async method => method === "models" ? { providers, configured: ["claude"] } : review);
  await act(async () => root.render(<ReviewPanel thread="17" open={vi.fn()} prefs={{}} />));
  expect(host.querySelector('[role="alert"]').textContent).toBe("The review did not finish, so it gave no findings.");
  expect(host.querySelector(".finding").textContent).toContain("Thin test");
  expect(host.querySelector(".reviewVerdict").textContent).toContain("Every finding so far is kept.");
  expect([...host.querySelectorAll(".review .sq.solid")].map(b => b.textContent)).toEqual(["Retry"]);
  await act(async () => action("Retry").click());
  expect(window.nova.call).toHaveBeenCalledWith("code_review.start", { thread: "17", provider: "claude", model: "default" });
});

test("a live prose burst advances between deliveries without replaying history or delaying completion", async () => {
  const frames = new Map();
  let id = 0;
  vi.stubGlobal("requestAnimationFrame", fn => { frames.set(++id, fn); return id; });
  vi.stubGlobal("cancelAnimationFrame", key => frames.delete(key));
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  const render = (text, streaming = true) => act(async () => root.render(<Reply text={text} streaming={streaming} inline />));
  const tick = async ms => {
    const next = [...frames.values()];
    frames.clear();
    await act(async () => next.forEach(fn => fn(ms)));
    return host.textContent;
  };
  const start = "These words are already on the screen.";
  await render(start);
  expect(host.textContent).toBe(start);
  await render(start + " Now");
  expect(host.textContent).toBe(start + " Now");
  const line = start + " Now we can read the next few words as they arrive.";
  const before = 1000;
  vi.spyOn(performance, "now").mockReturnValue(before);
  await render(line);
  const first = host.textContent;
  expect(first.length).toBeGreaterThan(start.length + 4);
  expect(first.length).toBeLessThan(line.length);
  const middle = await tick(before + 48);
  expect(middle.startsWith(first)).toBe(true);
  expect(middle.length).toBeGreaterThan(first.length);
  expect(middle.length).toBeLessThan(line.length);
  expect(await tick(before + 160)).toBe(line);
  expect(frames.size).toBe(0);

  const more = line + " Another group of words lands here.";
  await render(more);
  expect(host.textContent.length).toBeLessThan(more.length);
  await render(more + " And another one follows right behind it.");
  expect(host.textContent.startsWith(more)).toBe(true);
  await render(more, false);
  expect(host.textContent).toBe(more);
  expect(frames.size).toBe(0);
  expect(await tick(before + 1000)).toBe(more);
});

test("prose pacing respects motion preferences, replacement text and structured Markdown", async () => {
  const render = (text) => act(async () => root.render(<Reply text={text} streaming inline />));
  const first = "The";
  const next = first + " first reply is already here.";
  await render(first);
  await render(next);
  expect(host.textContent).toBe(next);
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  document.documentElement.dataset.motion = "low";
  try {
    await render(next + " More text arrives in one piece.");
    expect(host.textContent).toBe(next + " More text arrives in one piece.");
  } finally {
    delete document.documentElement.dataset.motion;
  }
  await render("Read");
  await render("Read **all the linked words together**");
  expect(host.querySelector("strong").textContent).toBe("all the linked words together");
  await render("Different");
  await render("Different words arrive in one big batch.");
  await render("A replacement message is visible immediately.");
  expect(host.textContent).toBe("A replacement message is visible immediately.");
});

test("advancing a burst leaves selected text in the live paragraph alone", async () => {
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  let advance;
  vi.stubGlobal("requestAnimationFrame", fn => { advance = fn; return 1; });
  const render = text => act(async () => root.render(<Reply text={text} streaming />));
  await render("Hello");
  const line = "Hello from the last frame before completion";
  await render(line);
  const node = host.querySelector("p").firstChild;
  window.getSelection().setBaseAndExtent(node, 0, node, 5);
  await act(async () => advance(performance.now() + 140));
  expect(host.textContent).toBe(line);
  expect(window.getSelection().toString()).toBe("Hello");
});

test("a prose delta inside code can be copied in full immediately", async () => {
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  const render = text => act(async () => root.render(<Reply text={"\x60\x60\x60js\n" + text} streaming inline />));
  await render('const welcome = "Hello');
  const code = 'const welcome = "Hello from the last frame before completion';
  await render(code);
  expect(host.querySelector("pre code").textContent.trimEnd()).toBe(code);
});

test.each([true, false])("finished stream flushes a pending paragraph with saved prompt %s", async prompt => {
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  // jsdom has no Web Animations for the Working indicator.
  const native = Element.prototype.animate;
  Element.prototype.animate = () => ({ startTime: 0, cancel() {} });
  onTestFinished(() => { Element.prototype.animate = native; });
  const messages = prompt ? [{ id: 1, role: "user", body: "Go", created_at: 0 }] : [];
  const render = (live, finished) => act(async () => root.render(<Transcript messages={messages}
    working live={live} finished={finished} artifacts={[]} open={vi.fn()} />));
  await render("Hello", false);
  await act(() => vi.dynamicImportSettled());
  const line = "Hello from the last frame before completion";
  await render(line, true);
  expect(host.querySelector("article").textContent).toBe(line);
  expect(host.querySelector("article.streaming")).toBeNull();
});

test("done between frames finishes the paragraph without replacing selected words", async () => {
  vi.stubGlobal("matchMedia", () => ({ matches: false }));
  const render = (text, streaming) => act(async () => root.render(<Reply text={text} streaming={streaming} />));
  await render("Hello", true);
  const line = "Hello from the last frame before completion";
  await render(line, true);
  const node = host.querySelector("p").firstChild;
  window.getSelection().setBaseAndExtent(node, 0, node, 5);
  await render(line, false);
  expect(host.textContent).toBe(line);
  expect(window.getSelection().toString()).toBe("Hello");
  expect(host.querySelector("p").firstChild).toBe(node);
});

test("large prose deltas advance every frame and snap on reduced motion or settlement", async () => {
  const media = { matches: false };
  vi.stubGlobal("matchMedia", () => media);
  const frames = new Map();
  let id = 0;
  vi.stubGlobal("requestAnimationFrame", fn => { frames.set(++id, fn); return id; });
  vi.stubGlobal("cancelAnimationFrame", key => frames.delete(key));
  vi.spyOn(performance, "now").mockReturnValue(1000);
  const render = (text, streaming = true) => act(async () => root.render(<Reply text={text} streaming={streaming} />));
  const line = "Start" + " a long batch: café 🌏".repeat(80);
  await render("Start");
  await render(line);
  for (const ms of [16, 32, 48]) {
    const previous = host.textContent;
    expect(frames.size).toBe(1);
    const [advance] = frames.values();
    frames.clear();
    await act(async () => advance(1000 + ms));
    expect(host.textContent.startsWith(previous)).toBe(true);
    expect(host.textContent.length).toBeGreaterThan(previous.length);
    expect(host.textContent.length).toBeLessThan(line.length);
    expect(line.startsWith(host.textContent)).toBe(true);
    expect(host.textContent.isWellFormed()).toBe(true);
  }
  media.matches = true;
  await act(async () => [...frames.values()].forEach(fn => fn(1064)));
  expect(host.textContent).toBe(line);
  await render(line + line);
  expect(host.textContent).toBe(line + line);
  media.matches = false;
  await render(line.repeat(3));
  expect(host.textContent.length).toBeLessThan(line.length * 3);
  await render(line.repeat(3), false);
  expect(host.textContent).toBe(line.repeat(3));
  expect(frames.size).toBe(0);
});

test("command previews remove only launchers and failed rows disclose the raw inputs", async () => {
  const { Steps, stripShellWrapper } = await import("../src/message");
  for (const shell of ["/bin/bash -lc", "/bin/zsh -lc", "bash -lc", "sh -c", "powershell -NoProfile -Command"])
    expect(stripShellWrapper(shell + " '  git status  '")).toBe("git status");
  expect(stripShellWrapper('bash -lc "echo ok"')).toBe("echo ok");
  expect(stripShellWrapper("echo sh -c 'pwd'")).toBe("echo sh -c 'pwd'");
  expect(stripShellWrapper("bash script.sh")).toBe("bash script.sh");
  const command = "/bin/bash -lc 'npm test'";
  const error = "schema error " + "invalid field ".repeat(60).trim();
  const rows = [{ text: "Used  update_plan  " + error, failed: true },
    { text: "Ran  " + command, command, detail: error, failed: true },
    { text: "Ran  " + command, command, commandStatus: "running" }];
  await act(async () => root.render(<Steps active seconds={4} rows={rows} />));
  expect(host.textContent).not.toContain(error);
  expect(host.querySelector(".now .what").textContent).toBe("npm test");
  const failed = host.querySelectorAll(".step[data-failed]");
  expect(failed[0].textContent).toContain("update_plan");
  expect(failed[1].textContent).toContain("npm test");
  for (const row of failed) {
    await act(async () => row.click());
    expect(row.nextElementSibling.textContent).toContain(error);
  }
  expect(failed[1].nextElementSibling.textContent).toContain(command);
});

test("Retry connection runs once while pending and the banner clears when the host returns", async () => {
  const pending = Promise.withResolvers();
  const check = vi.fn(() => pending.promise), computers = vi.fn();
  const draw = online => act(() => {
    root.render(<OfflineBanner host={{ thread: "7", online }} check={check} computers={computers} />);
  });
  draw(false);
  act(() => action("Retry connection").click());
  expect(action("Retrying…").disabled).toBe(true);
  act(() => action("Retrying…").click());
  expect(check).toHaveBeenCalledTimes(1);
  await act(async () => pending.resolve());
  expect(action("Retry connection").disabled).toBe(false);
  act(() => action("Open Computers").click());
  expect(computers).toHaveBeenCalledTimes(1);
  draw(true);
  expect(host.querySelector(".hostOffline")).toBeNull();
});

const planItems = [
  { text: "Read the navigation", status: "done" },
  { text: "Build the menu", status: "active" },
  { text: "Run the tests", status: "pending" },
];
const planRow = (id, items) => ({
  id, created_at: id, role: "agent", kind: "plan", body: JSON.stringify({ type: "plan", items }),
});
const planPrompt = { id: 1, created_at: 1, role: "user", kind: "text", body: "Add a menu" };
const drawPlan = (messages, working) => act(async () => root.render(
  <Transcript thread="7" messages={messages} working={working} live="" artifacts={[]} open={vi.fn()} />));

test("a live agent plan refreshes detail and stays at its first step through whole-list updates", async () => {
  let messages = [planPrompt];
  const store = new QueryStore(async () => ({ messages }));
  const detail = store.query("detail", { thread: "7" });
  onTestFinished(detail.subscribe(() => {}));
  const draw = async () => {
    await vi.waitFor(() => expect(detail.getSnapshot()?.data.messages).toEqual(messages));
    await drawPlan(detail.getSnapshot().data.messages, true);
  };
  await draw();
  expect(host.textContent).not.toContain("Updated the plan");
  const update = async row => {
    messages = [...messages, row];
    store.dispatch("thread://event", { thread_id: 7, event: JSON.parse(row.body) });
    await draw();
  };
  await update(planRow(2, planItems));
  const plan = host.querySelector(".steps .agentPlan");
  expect(plan?.textContent).toContain("Updated the plan");
  expect(plan.textContent).toContain("1 of 3 done");
  expect(plan.querySelector('[aria-label="Done"] path')).toBeTruthy();
  expect(plan.querySelector('[aria-label="Active"] circle + path')).toBeTruthy();
  expect(plan.querySelector('[aria-label="Pending"] circle:only-child')).toBeTruthy();
  await update({ id: 3, role: "agent", kind: "step", created_at: 3,
    body: JSON.stringify({ type: "step", label: "Read", target: "menu.ts" }) });
  await update(planRow(4, [{ text: "Verify the menu", status: "active" }]));
  expect(host.querySelectorAll(".agentPlan")).toHaveLength(1);
  expect(host.querySelector(".agentPlan")).toBe(plan);
  expect(plan.textContent).toContain("0 of 1 done");
  expect(plan.textContent).toContain("Verify the menu");
  expect(plan.textContent).not.toContain("Build the menu");
  expect(host.textContent.indexOf("menu.ts")).toBeGreaterThan(host.textContent.indexOf("Verify the menu"));
  await update(planRow(5, []));
  expect(host.querySelector(".agentPlan")).toBeNull();
});

test("reopening a finished run shows the latest stored agent plan under Steps", async () => {
  await drawPlan([planPrompt, planRow(2, planItems.slice(0, 1)), planRow(3, planItems)], false);
  await act(async () => host.querySelector(".steps .head").click());
  expect(host.querySelectorAll(".agentPlan")).toHaveLength(1);
  expect(host.textContent).toContain("1 of 3 done");
  expect([...host.querySelectorAll(".agentPlan li")].map(item => item.textContent)).toEqual(planItems.map(i => i.text));
});

test("compaction settles in place and an interrupted start never claims success", async () => {
  const boundary = (id, running) => ({ id, role: "agent", kind: "compaction", created_at: id,
    body: JSON.stringify({ type: "compaction", running, before: 164000, after: running ? null : 18000 }) });
  const messages = [{ id: 1, role: "user", kind: "text", body: "Review", created_at: 1 }, boundary(2, true)];
  const draw = working => act(async () => root.render(<Transcript messages={[...messages]} working={working}
    changes={[]} artifacts={[]} open={vi.fn()} live="" />));
  await draw(true);
  expect(host.querySelector(".shimmer")?.textContent).toBe("Compacting context");
  await draw(false);
  expect(host.textContent).not.toMatch(/Compact/);
  messages.push(boundary(3, false));
  await draw(true);
  expect(host.textContent).not.toContain("Compacting context");
  expect(host.textContent).toContain("Compacted context");
  expect(host.textContent).toContain("164,000 → 18,000");
});

test("parenthesized file links and embeds activate once without navigating the renderer", async () => {
  const open = vi.fn(), follow = vi.fn();
  const text = "([when to use which](docs/when-to-use-which.md)) ![chart](plot.png) ![](page.html) " +
    "[source](file:///studio/src/app.ts#L10) [![site](icon.png)](https://example.org) " +
    "![unsafe](javascript:run) [escape](/tmp/../studio/src/app.ts)";
  await act(async () => root.render(<Follow.Provider value={follow}>
    <ProjectFiles.Provider value={{ root: "/studio", list: ["src/app.ts"], open }}>
      <Reply text={text} />
    </ProjectFiles.Provider>
  </Follow.Provider>));
  const links = [...host.querySelectorAll("a")];
  for (const label of ["when to use which", "chart", "page.html", "source", "site"]) {
    const link = links.find(a => a.textContent === label);
    expect(link, label).toBeDefined();
    expect(link.tabIndex).toBe(0);
    const click = new MouseEvent("click", { bubbles: true, cancelable: true });
    (link.querySelector("svg") || link).dispatchEvent(click);
    expect(click.defaultPrevented).toBe(true);
  }
  expect(host.querySelector("a a, img")).toBeNull();
  expect(links.find(a => a.textContent === "escape").tabIndex).toBe(-1);
  expect(open.mock.calls).toEqual([["docs/when-to-use-which.md", undefined], ["plot.png", undefined],
    ["page.html", undefined], ["src/app.ts", 10]]);
  expect(follow.mock.calls).toEqual([["https://example.org"]]);
});
