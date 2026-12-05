// Two friends check: run on each of two machines, this proves two separate people (two profiles, each its own key
// and name) add each other with a friend code, a chat between them carries a message both ways, and a workspace one
// shares with the other ends with the same two people in it on both, with no direct path at all (the node binds no
// direct transport).
//
//   maker:   node scripts/two-friends-check.mjs maker --node <two_computers test binary>
//   joiner:  node scripts/two-friends-check.mjs joiner --node <two_computers test binary>
//
// The binary is the one `two-computers-check.mjs` uses (cargo test -p seq-shell --features peers --test two_computers
// --no-run). The maker prints a friend code; carry it to the joiner's prompt. Both sides must print PASS. Nothing but
// the code and the step names is printed: no keys, no profiles.
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { question, stamp, startNode, until } from "./two-computers-check.mjs";

export const STEPS = ["friend", "approve", "chat out", "chat back", "workspace", "relay-only"];

const STEP_MS = 150_000;

/** The person each end is: the maker of the code and the friend who joins with it. */
export const PEOPLE = { maker: "Ana", joiner: "Sam" };

async function friends(node) {
  return (await node.ask({ cmd: "friends" })).friends ?? [];
}

/** The code-and-yes half, different on each end. Returns when each lists the other as their one friend. */
async function befriend(role, node, wait, code) {
  const other = PEOPLE[role === "maker" ? "joiner" : "maker"];
  const isFriend = async () => {
    const f = await friends(node);
    return f.length === 1 && f[0].name === other;
  };
  if (role === "maker") {
    const made = (await node.must({ cmd: "friend_code" })).code;
    console.log(`friend code (carry it to the other machine): ${made}`);
    const asked = await wait(async () => ((await node.ask({ cmd: "joins" })).joins ?? []).length > 0);
    if (!asked) return { friend: "the other person's request never arrived" };
    await node.must({ cmd: "friend_approve" });
    stamp("yes");
    return (await wait(isFriend)) ? { friend: true, approve: true } : { approve: `${other} is not a friend after the yes` };
  }
  code ??= await question("friend code from the maker: ");
  const joined = await node.must({ cmd: "join", code }, 120_000);
  if (joined.result?.reply !== "pending") return { friend: `the code did not wait for a yes: ${JSON.stringify(joined.result)}` };
  if (!(await wait(isFriend))) return { approve: `${other}'s yes never arrived` };
  stamp("yes seen");
  return { friend: true, approve: true };
}

/** The chat between them: the maker starts it with the friend, the friend accepts; both see two people in it. */
async function openChat(role, node, wait) {
  let chat;
  if (role === "maker") {
    chat = (await node.must({ cmd: "start_chat" })).chat;
  } else {
    const invited = await wait(async () => ((await node.ask({ cmd: "invitations" })).list ?? []).length > 0);
    if (!invited) return null;
    chat = (await node.must({ cmd: "accept" })).chat;
  }
  const both = await wait(async () => (await node.ask({ cmd: "people_in", chat })).people === 2);
  return both ? chat : null;
}

/** A workspace the maker shares with the friend: the friend's yes, then both list the same two people in it. */
async function shareWorkspace(role, node, wait) {
  let team;
  if (role === "maker") {
    team = (await node.must({ cmd: "ws_share", name: "Two friends check" })).team;
    await node.must({ cmd: "ws_invite", team });
  } else {
    const pending = async () => ((await node.ask({ cmd: "ws_invites" })).received ?? []).some((i) => i.state === "pending");
    if (!(await wait(pending))) return "the workspace invite never arrived";
    team = (await node.must({ cmd: "ws_join" })).team;
  }
  const both = async () => (await node.ask({ cmd: "ws_people", team })).people === 2;
  return (await wait(both)) || "both people are not in the shared workspace";
}

/** The whole check against one already-started node: each step name ends true or carries why it failed. */
export async function check(role, node, { stepMs = STEP_MS, code } = {}) {
  const wait = (done) => until(stepMs, done);
  const up = await wait(async () => {
    const s = (await node.ask({ cmd: "status" })).status;
    return s?.link === "online" && typeof s?.relay === "string";
  });
  if (!up) return { friend: "the node never came up on a relay" };
  const out = await befriend(role, node, wait, code);
  if (out.approve !== true) return out;
  const chat = await openChat(role, node, wait);
  if (!chat) return { ...out, "chat back": "the chat between the two never had both people in it" };
  const [mine, theirs] = role === "maker" ? ["maker", "joiner"] : ["joiner", "maker"];
  const heard = (text) => wait(async () => (await node.ask({ cmd: "heard", chat, text })).heard === true);
  await node.must({ cmd: "say", chat, text: `two-friends check from the ${mine}` });
  // `saw` is sent only after the other's line is here, so the other's "saw" reaching me proves mine reached them.
  if (!(await heard(`check from the ${theirs}`))) return { ...out, "chat back": "the other person's line never arrived here" };
  out["chat back"] = true;
  await node.must({ cmd: "say", chat, text: `saw from the ${mine}` });
  out["chat out"] = (await heard(`saw from the ${theirs}`))
    || "the other person's acknowledgement never arrived, so my line may not have reached them";
  out.workspace = await shareWorkspace(role, node, wait);
  out["relay-only"] = (await wait(async () => {
    const peers = (await node.ask({ cmd: "status" })).status?.peers ?? [];
    return peers.length > 0 && peers.every((p) => p.direct === false);
  })) || "a direct path is in use";
  // Parting: the node is killed when this returns, so stay up until the other end is done too; a last line still in
  // flight would die with it and fail the other end. Not a step: a parting that never arrives fails nothing.
  await node.must({ cmd: "say", chat, text: `done from the ${mine}` });
  await heard(`done from the ${theirs}`);
  return out;
}

/** Print the step list with PASS or the one failing reason, return the exit code (0 = all passed). */
export function report(results) {
  for (const s of STEPS) {
    const r = results[s];
    console.log(r === true ? `PASS ${s}` : `FAIL ${s}: ${r ?? "this step never ran"}`);
  }
  return STEPS.every((s) => results[s] === true) ? 0 : 1;
}

async function main(argv) {
  const role = argv[2];
  const at = argv.indexOf("--node");
  const bin = at >= 0 ? argv[at + 1] : undefined;
  if (!["maker", "joiner"].includes(role) || !bin) {
    console.error("usage: two-friends-check.mjs maker|joiner --node <two_computers test binary>");
    return 2;
  }
  const profile = mkdtempSync(join(tmpdir(), `seq-two-friends-${role}-`));
  const node = startNode(bin, { name: `friend-${role}`, profile, person: PEOPLE[role] });
  try {
    return report(await check(role, node));
  } catch (e) {
    console.log(`FAIL ${e.message ?? e}`);
    return 1;
  } finally {
    node.close();
  }
}

if (process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1]) {
  process.exit(await main(process.argv));
}
