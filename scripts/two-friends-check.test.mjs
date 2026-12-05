// Run: node --test scripts/two-friends-check.test.mjs
// The two-friends check's step list and exit code, against two fake nodes that answer the node's JSON commands the way
// two people's machines do: the rust nodes and the relay are not part of this test.
import test from "node:test";
import assert from "node:assert/strict";
import { PEOPLE, STEPS, check, report } from "./two-friends-check.mjs";

const quiet = async (f) => {
  const l = console.log;
  console.log = () => {};
  try {
    return await f();
  } finally {
    console.log = l;
  }
};

/** Two people's machines wired together in memory: a friend request, a yes, a chat invite, lines both ways. */
function fakePair({ direct = false, deliver = true, approveLands = true, wsLands = true, slow } = {}) {
  const s = { asked: false, friends: false, invited: false, accepted: false, wsInvited: false, wsJoined: false };
  const lines = { maker: [], joiner: [] };
  const closed = { maker: false, joiner: false };
  // `slow` ({ from, prefix, ms }) holds one sender's matching lines in flight; a node killed meanwhile loses them.
  const send = (me, other, text) => {
    if (slow && slow.from === me && text.startsWith(slow.prefix)) {
      setTimeout(() => closed[me] || lines[other].push(text), slow.ms);
    } else lines[other].push(text);
  };
  const mk = (me, other) => ({
    async ask(v) {
      const ok = (x) => ({ ok: true, ...x });
      switch (v.cmd) {
        case "status":
          return ok({ status: { link: "online", relay: "https://relay/", peers: s.friends ? [{ direct }] : [] } });
        case "friend_code":
          return ok({ code: "FRIEND-CODE" });
        case "join":
          s.asked = true;
          return ok({ result: { reply: "pending" } });
        case "joins":
          return ok({ joins: s.asked && !s.friends ? [{ request: "r1" }] : [] });
        case "friend_approve":
          s.friends = approveLands;
          return ok({});
        case "friends":
          return ok({ friends: s.friends ? [{ key: "k", name: PEOPLE[other] }] : [] });
        case "start_chat":
          s.invited = true;
          return ok({ chat: "c1" });
        case "invitations":
          return ok({ list: s.invited ? [{ chat_id: "c1" }] : [] });
        case "accept":
          s.accepted = true;
          return ok({ chat: "c1" });
        case "people_in":
          return ok({ people: s.accepted && v.chat === "c1" ? 2 : 1 });
        case "say":
          lines[me].push(v.text);
          if (deliver) send(me, other, v.text);
          return ok({});
        case "heard":
          return ok({ heard: lines[me].some((t) => t.includes(v.text)) });
        case "ws_share":
          return ok({ team: "ws-1" });
        case "ws_invite":
          s.wsInvited = wsLands;
          return ok({ id: "i1" });
        case "ws_invites":
          return ok({ sent: [], received: me === "joiner" && s.wsInvited && !s.wsJoined ? [{ id: "i1", team: "ws-1", state: "pending" }] : [] });
        case "ws_join":
          s.wsJoined = true;
          return ok({ team: "ws-1" });
        case "ws_people":
          return ok({ people: s.wsJoined && v.team === "ws-1" ? 2 : 1 });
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
  });
  return { maker: mk("maker", "joiner"), joiner: mk("joiner", "maker") };
}

// Each end kills its node the moment its check returns, as main() does.
const end = (node) => (r) => (node.close(), r);
const run = (nodes, opts = {}) =>
  Promise.all([
    check("maker", nodes.maker, opts).then(end(nodes.maker)),
    check("joiner", nodes.joiner, { ...opts, code: "FRIEND-CODE" }).then(end(nodes.joiner)),
  ]);

test("the step list is the six the run reports, in order", () => {
  assert.deepEqual(STEPS, ["friend", "approve", "chat out", "chat back", "workspace", "relay-only"]);
});

test("the two ends are two people with two names", () => {
  assert.notEqual(PEOPLE.maker, PEOPLE.joiner);
});

test("two people who add each other and chat pass every step", async () => {
  const [m, j] = await run(fakePair(), { stepMs: 10_000 });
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

test("negative control: lines that never cross fail chat back and the run", async () => {
  // Long enough for the joiner's accept (one 400 ms poll) to land before the maker stops waiting for it.
  const [m, j] = await run(fakePair({ deliver: false }), { stepMs: 1500 });
  for (const r of [m, j]) {
    assert.equal(r["chat back"], "the other person's line never arrived here");
    assert.equal(await quiet(() => report(r)), 1);
  }
});

test("negative control: a yes that never lands fails approve on both ends", async () => {
  const [m, j] = await run(fakePair({ approveLands: false }), { stepMs: 300 });
  assert.equal(m.approve, "Sam is not a friend after the yes");
  assert.equal(j.approve, "Ana's yes never arrived");
  for (const r of [m, j]) assert.equal(await quiet(() => report(r)), 1);
});

test("negative control: a workspace invite that never lands fails workspace on both ends", async () => {
  const [m, j] = await run(fakePair({ wsLands: false }), { stepMs: 1500 });
  assert.equal(m.workspace, "both people are not in the shared workspace");
  assert.equal(j.workspace, "the workspace invite never arrived");
  for (const r of [m, j]) assert.equal(await quiet(() => report(r)), 1);
});

test("a direct path anywhere fails relay-only", async () => {
  const [m] = await run(fakePair({ direct: true }), { stepMs: 10_000 });
  assert.equal(m["relay-only"], "a direct path is in use");
  assert.equal(await quiet(() => report(m)), 1);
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
