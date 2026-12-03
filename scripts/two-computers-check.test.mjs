// Run: node --test scripts/two-computers-check.test.mjs
// The two-computers check's step list and exit code, against two fake nodes that answer the node's JSON commands the
// way linked machines do — the rust nodes and the relay are not part of this test.
import test from "node:test";
import assert from "node:assert/strict";
import { STEPS, check, report } from "./two-computers-check.mjs";

const quiet = async (f) => {
  const l = console.log;
  console.log = () => {};
  try {
    return await f();
  } finally {
    console.log = l;
  }
};

/** Two ends of a link, wired together in memory: `say` lands in the other's log, `remember` in both stores. */
function fakePair({ direct = false, deliver = true, slow, env = true, owned = true } = {}) {
  const s = { joined: false, approved: false, linked: false };
  const heard = { maker: [], joiner: [] };
  const closed = { maker: false, joiner: false };
  // `slow` ({ from, prefix, ms }) holds one sender's matching lines in flight; a node killed meanwhile loses them.
  const send = (me, other, text) => {
    if (slow && slow.from === me && text.startsWith(slow.prefix)) {
      setTimeout(() => closed[me] || heard[other].push(text), slow.ms);
    } else heard[other].push(text);
  };
  const mems = { maker: [], joiner: [] };
  const threads = { maker: [], joiner: [] };
  const keys = { maker: "aa11", joiner: "bb22" };
  const mk = (me, other) => ({
    async ask(v) {
      const ok = (x) => ({ ok: true, ...x });
      switch (v.cmd) {
        case "status":
          return ok({ status: { link: "online", relay: "https://relay/", peers: s.linked ? [{ direct }] : [] } });
        case "device_code":
          return ok({ code: "CHECK-CODE" });
        case "join":
          s.joined = true;
          return ok({ result: { reply: "pending" } });
        case "devices":
          return ok({
            list: {
              waiting: s.joined ? [{ request: "r1" }] : [],
              confirm: s.approved ? [{ request: "r1" }] : [],
              devices: [{ key: keys[me], this: true }, ...(s.linked ? [{ key: keys[other] }] : [])],
            },
          });
        case "approve":
          s.approved = true;
          return ok({});
        case "confirm":
          s.linked = s.approved;
          return ok({});
        case "say":
          heard[me].push(v.text);
          if (deliver) send(me, other, v.text);
          return ok({});
        case "heard":
          return ok({ heard: heard[me].some((t) => t.includes(v.text)) });
        case "remember":
          mems[me].push(v.text);
          if (deliver) mems[other].push(v.text);
          return ok({ uid: "u1" });
        case "has_text":
          return ok({ has: mems[me].some((t) => t.includes(v.text)) });
        case "make_thread":
          threads[me].push({ title: v.title, status: "idle", uid: v.text ? `m-${me}-${threads[me].length}` : undefined });
          return ok({ thread: threads[me].length, uid: threads[me].at(-1).uid ?? null });
        case "copy_of": {
          // The other's thread as the sync left it here: its owner named by key (`owned`) and its message's uid.
          const t = deliver ? threads[other].find((x) => x.title === v.title) : undefined;
          return ok({ key: t && owned ? keys[other] : null, uids: t?.uid ? [t.uid] : [] });
        }
        case "env":
          if (!env) return { ok: false, error: "That computer did not answer." };
          if (v.method === "threads_list") return ok({ value: { threads: threads[other] } });
          if (v.method === "dir_list") return ok({ value: { path: null, entries: [{ name: "home", dir: true }] } });
          return { ok: false, error: `No command ${v.method}.` };
        default:
          return { ok: false, error: `not a command: ${v.cmd}` };
      }
    },
    async must(v) {
      const r = await this.ask(v);
      if (r.ok !== true) throw new Error(r.error);
      return r;
    },
    close() {
      closed[me] = true;
    },
    transcript() {
      return "a fake node";
    },
  });
  return { maker: mk("maker", "joiner"), joiner: mk("joiner", "maker") };
}

// Each end kills its node the moment its check returns, as main() does.
const end = (node) => (r) => (node.close(), r);
const run = (nodes, opts = {}) =>
  Promise.all([
    check("maker", nodes.maker, opts).then(end(nodes.maker)),
    check("joiner", nodes.joiner, { ...opts, code: "CHECK-CODE" }).then(end(nodes.joiner)),
  ]);

test("the step list is the seven the run reports, in order", () => {
  assert.deepEqual(STEPS, ["link", "approve", "sync out", "sync back", "threads and folders", "copies", "relay-only"]);
});

test("two linked ends pass every step", async () => {
  const nodes = fakePair();
  const [m, j] = await run(nodes, { stepMs: 10_000 });
  for (const r of [m, j]) {
    for (const s of STEPS) assert.equal(r[s], true, `${s}: ${r[s]}`);
    assert.equal(await quiet(() => report(r)), 0);
  }
});

test("an end whose last line is still in flight stays up until the other end is done", async () => {
  // The maker hears the joiner's "saw" first, so without a parting it would be killed with its own "saw" in flight.
  const [m, j] = await run(fakePair({ slow: { from: "maker", prefix: "saw", ms: 2000 } }), { stepMs: 10_000 });
  for (const r of [m, j]) for (const s of STEPS) assert.equal(r[s], true, `${s}: ${r[s]}`);
});

test("negative control: a step that cannot complete fails the run and names itself", async () => {
  const nodes = fakePair({ deliver: false });
  const [m, j] = await run(nodes, { stepMs: 300 });
  for (const r of [m, j]) {
    assert.equal(r["sync back"] === true, false);
    const code = await quiet(() => report(r));
    assert.equal(code, 1);
  }
});

test("an end that cannot see the other's threads and folders fails that step", async () => {
  const [m, j] = await run(fakePair({ env: false }), { stepMs: 2000 });
  for (const r of [m, j]) {
    assert.equal(r["threads and folders"], "the other computer's threads or folders never came over the env channel");
    assert.equal(r["sync back"], true, "the steps before it still pass");
    assert.equal(await quiet(() => report(r)), 1);
  }
});

test("a copy that does not name its owner's key fails copies", async () => {
  const [m, j] = await run(fakePair({ owned: false }), { stepMs: 2000 });
  for (const r of [m, j]) {
    assert.equal(
      r.copies,
      "the other computer's thread never arrived here as its copy, with its key and its message's uid",
    );
    assert.equal(r["threads and folders"], true, "the steps before it still pass");
    assert.equal(await quiet(() => report(r)), 1);
  }
});

test("a direct path anywhere fails relay-only", async () => {
  const nodes = fakePair({ direct: true });
  const [m] = await run(nodes, { stepMs: 10_000 });
  assert.equal(m["relay-only"], "a direct path is in use");
  assert.equal(await quiet(() => report(m)), 1);
});

test("a machine that never comes up fails at link", async () => {
  const nodes = fakePair();
  const dead = { ...nodes.maker, ask: async () => ({ ok: true, status: { link: "offline" } }) };
  const r = await check("maker", dead, { stepMs: 300 });
  assert.equal(r.link, "the node never came up on a relay");
  assert.equal(await quiet(() => report(r)), 1);
});

test("the maker stamps its yes and the joiner the moment it sees it", async () => {
  const l = console.log;
  const said = [];
  console.log = (s) => said.push([String(s), Date.now()]);
  let results;
  try {
    results = await run(fakePair(), { stepMs: 10_000 });
  } finally {
    console.log = l;
  }
  for (const r of results) assert.equal(r.approve, true);
  const at = (what) => {
    const hit = said.filter(([s]) => new RegExp(`^${what} at \\d{13}$`).test(s));
    assert.equal(hit.length, 1, `one "${what} at" line: ${JSON.stringify(said)}`);
    return Number(hit[0][0].split(" at ")[1]);
  };
  assert.ok(at("yes seen") >= at("yes"), "seen after the yes");
});
