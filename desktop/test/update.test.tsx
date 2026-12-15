import React from "react";
import { test } from "node:test";
import assert from "node:assert/strict";
import { createRequire } from "node:module";
import { register } from "node:module";
import { renderToStaticMarkup } from "react-dom/server";
import type { ConnectMachine, UpdateOffer } from "../src/api";
import type { Step } from "../src/update";
import type { Fleet } from "../src/update_sheet";

register(
  "data:text/javascript," +
    encodeURIComponent(
      'export async function load(url, context, next) { if (/\\.(css|svg|png)(\\?.*)?$/.test(url)) return { format: "module", source: "export default \'\'", shortCircuit: true }; return next(url, context); }',
    ),
);
const g = globalThis as any;
g.window = g;
g.matchMedia = () => ({ matches: false, addEventListener() {}, removeEventListener() {} });
g.nova = { call: async () => null, listen: () => () => {}, openExternal: async () => {} };

const updater = createRequire(import.meta.url)("../updater.cjs");
const ui = { ...(await import("../src/update")), ...(await import("../src/update_sheet")) };

// The engine's update_check answer: verified releases, newest first, each with its manifest's notes.
const checked = {
  refused: null,
  releases: [
    { version: "0.3.3", notes: "- **Fleet updates.** Every computer at once.\n- Faster start", url: "u", sha256: "a", size: 1 },
    { version: "0.3.2", notes: "Fixes a crash on resume. Tightens the rail.", url: "u", sha256: "b", size: 1 },
    { version: "0.3.1", notes: "", url: "u", sha256: "c", size: 1 },
    { version: "0.3.0", notes: "- The running one", url: "u", sha256: "d", size: 1 },
    { version: "0.2.3", notes: "- Older", url: "u", sha256: "e", size: 1 },
  ],
};

test("versions compare as three numbers, never as text", () => {
  assert.equal(updater.compare("0.10.0", "0.9.9"), 1);
  assert.equal(updater.compare("v0.3.0", "0.3.0"), 0);
  assert.equal(updater.compare("0.3.0", "0.3.1"), -1);
  assert.equal(updater.semver("0.3.3-rc.1"), null);
  assert.throws(() => updater.compare("latest", "0.3.0"));
  assert.equal(ui.newer("0.10.0", "0.9.0"), true);
  assert.equal(ui.newer("0.3.0", "0.3.0"), false);
  assert.equal(ui.newer(null, "0.3.0"), false);
});

test("a person three releases behind sees every skipped release's highlights, newest first", () => {
  const offer = updater.rollup(checked, "0.3.0");
  assert.equal(offer.current, "0.3.0");
  assert.equal(offer.latest, "0.3.3");
  // product-copy: begin
  assert.equal(offer.url, "https://github.com/naidx0/nova/releases/tag/v0.3.3");
  // product-copy: end
  assert.deepEqual(offer.releases.map((r: { version: string }) => r.version), ["0.3.3", "0.3.2", "0.3.1"]);
  assert.deepEqual(offer.releases[0].notes, ["Fleet updates", "Faster start"]);
  assert.deepEqual(offer.releases[1].notes, ["Fixes a crash on resume", "Tightens the rail"]);
  assert.deepEqual(offer.releases[2].notes, []);
  assert.equal(offer.release.version, "0.3.3", "the newest is what installs");
  // Order of the feed does not matter, and nothing is offered at or above the newest.
  assert.equal(updater.rollup({ releases: [...checked.releases].reverse() }, "0.3.0").latest, "0.3.3");
  assert.equal(updater.rollup(checked, "0.3.3"), null);
  assert.equal(updater.rollup(checked, "0.4.0"), null);
});

test("a refused feed offers nothing, whatever it lists", () => {
  assert.equal(updater.rollup({ ...checked, refused: "found an update it could not verify" }, "0.3.0"), null);
  assert.equal(updater.rollup(null, "0.3.0"), null);
  assert.equal(updater.rollup(checked, "not a version"), null);
});

test("highlights stay short: a bold lead, else the first sentence, cut at 120 characters", () => {
  assert.deepEqual(updater.notes("- **Lead.** body text\n* plain bullet. second sentence"), ["Lead", "plain bullet"]);
  const long = updater.notes("- " + "word ".repeat(60))[0];
  assert.ok(long.length <= 120 && long.endsWith("…"));
  assert.equal(updater.notes(Array(10).fill("- item").join("\n")).length, 6);
});

function deps(over: Record<string, unknown> = {}) {
  const did: string[] = [];
  return {
    did,
    args: {
      found: updater.rollup(checked, "0.3.0"),
      resume: { thread: "42", page: "Thread" },
      platform: "win32",
      packaged: true,
      pid: 4242,
      execPath: "C:\\Users\\a\\AppData\\Local\\Programs\\Example\\sequence.exe",
      request: async (method: string, params: { release: { version: string } }) => {
        did.push(method + " " + params.release.version);
        return "C:\\data\\updates\\0.3.3\\1";
      },
      exists: () => true,
      saveResume: (s: unknown) => did.push("resume " + JSON.stringify(s)),
      launch: (plan: { command: string }) => did.push("launch " + plan.command),
      quit: () => did.push("quit"),
      ...over,
    },
  };
}

test("a download whose SHA-256 does not match is refused before anything is touched", async () => {
  // The engine checks size and SHA-256 against the signed manifest (update.rs, a_bad_checksum_or_size_is_refused_and_not_kept).
  const { did, args } = deps({
    request: async () => {
      throw Error("The download's checksum does not match the release. It was not kept.");
    },
  });
  await assert.rejects(updater.install(args), /checksum does not match/);
  assert.deepEqual(did, [], "no thread saved, no swap started, no quit");
});

test("an incomplete download, a source run, or nothing to install never swaps", async () => {
  const partial = deps({ exists: (p: string) => !p.endsWith("seq-bridge.exe") });
  await assert.rejects(updater.install(partial.args), /not a whole/);
  assert.deepEqual(partial.did, ["update_download 0.3.3"]);
  const source = deps({ packaged: false });
  await assert.rejects(updater.install(source.args), /source run/);
  assert.deepEqual(source.did, ["update_download 0.3.3"]);
  const none = deps({ found: undefined });
  await assert.rejects(updater.install(none.args), /up to date/);
  assert.deepEqual(none.did, []);
  const linux = deps({ platform: "linux" });
  await assert.rejects(updater.install(linux.args));
  assert.deepEqual(linux.did, ["update_download 0.3.3"]);
});

test("a verified update saves the open thread, starts the swap, then quits", async () => {
  const { did, args } = deps();
  assert.deepEqual(await updater.install(args), { version: "0.3.3" });
  assert.deepEqual(did, [
    "update_download 0.3.3",
    'resume {"thread":"42","page":"Thread"}',
    "launch powershell.exe",
    "quit",
  ]);
});

test("the swap waits for this app, copies the verified folder in, and opens the app again", () => {
  const win = updater.swap("win32", { pid: 7, staged: "C:\\d\\it's", root: "C:\\Example" });
  const script = win.args.at(-1);
  assert.match(script, /Wait-Process -Id 7 /);
  assert.match(script, /-LiteralPath 'C:\\d\\it''s'/, "a quote in a path is escaped");
  assert.match(script, /sequence\.exe/);
  const mac = updater.swap("darwin", { pid: 9, staged: "/d/$(x)", root: "/Applications/Example.app" });
  assert.equal(mac.command, "/bin/sh");
  assert.deepEqual(mac.args.slice(3), ["9", "/d/$(x)", "/Applications/Example.app"], "paths are arguments, never script");
  assert.ok(!mac.args[1].includes("/d/"));
  assert.equal(updater.installRoot("darwin", "/Applications/Example.app/Contents/MacOS/sequence"), "/Applications/Example.app");
  assert.equal(updater.installRoot("win32", "C:\\Example\\sequence.exe"), "C:\\Example");
  assert.throws(() => updater.swap("linux", { pid: 1, staged: "a", root: "b" }));
});

test("only a thread id and a page name come back after the restart", () => {
  assert.deepEqual(updater.resumeState({ thread: "12", page: "Thread", extra: "x" }), { thread: "12", page: "Thread" });
  assert.deepEqual(updater.resumeState({ thread: "../../x", page: "<script>" }), null);
  assert.equal(updater.resumeState(null), null);
});

const offer: UpdateOffer = updater.rollup(checked, "0.3.0");
const machine = (over: Partial<ConnectMachine>): ConnectMachine => ({
  key: "aa".repeat(32), name: "Studio", this: false, state: "Active", online: true,
  transport: "Relay", rtt_ms: 20, os: "macos", providers: [], ...over,
});

test("the rail shows the cloud button only when an update waits, titled with its version", () => {
  assert.equal(renderToStaticMarkup(<ui.UpdateRail offer={null} open={() => {}} expanded={false} />), "");
  const html = renderToStaticMarkup(<ui.UpdateRail offer={offer} open={() => {}} expanded={false} />);
  assert.match(html, /<button[^>]*class="updateRail"/);
  assert.match(html, /title="Update to v0\.3\.3"/);
  assert.match(html, /class="updateDot"/);
});

test("the sheet shows the jump, every skipped release, and offers the fleet only with another online computer", () => {
  const sheet = (rows: ConnectMachine[], step: Step = { kind: "idle" }) =>
    renderToStaticMarkup(<ui.UpdateSheet offer={offer} step={step} install={() => {}} refresh={async () => null} clear={() => {}}
      rows={rows} close={() => {}} openExternal={() => {}} />);
  const html = sheet([machine({ this: true }), machine({ key: "bb".repeat(32), online: false })]);
  assert.match(html, /role="dialog"/);
  assert.match(html, /v0\.3\.0<span aria-hidden="true">→<\/span>v0\.3\.3/);
  for (const v of ["v0.3.3", "v0.3.2", "v0.3.1"]) assert.ok(html.includes("<h3>" + v + "</h3>"), v);
  assert.ok(!html.includes("v0.2.3"));
  assert.match(html, /<li>Fleet updates<\/li>/);
  assert.match(html, /Update this computer/);
  assert.match(html, /Release notes on GitHub/);
  assert.match(html, /<button class="link">Check now<\/button>/);
  assert.ok(!html.includes("Update all online machines"), "no other computer is online");
  assert.match(sheet([machine({ this: true }), machine({})]), /Update all online machines \(1\)/);
  const loading = sheet([], { kind: "download", done: 25, total: 100 });
  assert.match(loading, /role="progressbar"[^>]*aria-valuenow="25"/);
  assert.match(loading, /<button class="sq solid" disabled="">Downloading/);
  assert.match(sheet([], { kind: "error", message: "The download's checksum does not match the release." }),
    /role="alert"[^>]*>The download&#x27;s checksum does not match/);
});

test("Update all online machines asks each computer, and shows Queued, Updating, Offline, then Updated", async () => {
  const a = machine({ key: "aa".repeat(32), name: "Studio" });
  const b = machine({ key: "bb".repeat(32), name: "Laptop" });
  const log: string[] = [];
  const asked: string[] = [];
  await ui.dispatchFleet([a, b], "0.3.3", (key, name, state) => log.push(name + " " + state), async (key, version) => {
    asked.push(key.slice(0, 2) + " " + version);
    if (key === b.key) throw Error("That computer is not online");
  });
  assert.deepEqual(asked, ["aa 0.3.3", "bb 0.3.3"]);
  assert.deepEqual(log.slice(0, 2), ["Studio Queued", "Laptop Queued"]);
  assert.deepEqual(log.slice(2).sort(), ["Laptop Offline", "Studio Updating"]);
  const fleet: Fleet = { [a.key]: { name: "Studio", state: "Updating" }, [b.key]: { name: "Laptop", state: "Offline" } };
  assert.deepEqual(ui.settle(fleet, [{ ...a, version: "0.3.2" }], "0.3.3"), fleet, "still on the old version");
  assert.deepEqual(ui.settle(fleet, [{ ...a, online: false, version: "0.3.3" }], "0.3.3"), fleet, "restarting");
  assert.equal(ui.settle(fleet, [{ ...a, version: "0.3.3" }, { ...b, version: "0.3.3" }], "0.3.3")[a.key].state, "Updated");
  assert.equal(ui.settle(fleet, [{ ...b, version: "0.3.3" }], "0.3.3")[b.key].state, "Offline");
});

test("the check runs at launch and every four hours, never twice at once, and stops on quit", async () => {
  let tick: (() => void) | undefined, every = 0, cleared = false, runs = 0;
  let finish: (() => void) | undefined;
  const timers = {
    setInterval: (fn: () => void, ms: number) => { tick = fn; every = ms; return 7; },
    clearInterval: (id: number) => { cleared = id === 7; },
  };
  const check = () => { runs++; return new Promise<void>((done) => { finish = done; }); };
  const poller = updater.poll(check, timers);
  assert.equal(runs, 1, "checked at launch");
  assert.equal(every, 4 * 60 * 60 * 1000);
  tick!();
  assert.equal(poller.now(), poller.now(), "a check asked for while one runs shares it");
  assert.equal(runs, 1, "no second check while the first is out");
  finish!();
  await new Promise((r) => setTimeout(r, 0));
  tick!();
  assert.equal(runs, 2, "the interval checks again");
  poller.stop();
  assert.ok(cleared, "quit clears the interval");
});
