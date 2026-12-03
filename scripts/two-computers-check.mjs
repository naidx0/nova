// Two computers check (d4): run on each of two machines, this proves a device code links them, the link's chat and
// memory cross it both ways, each sees the other's threads and folders, and holds a copy of the other's thread that
// names its owner by key with its message under the uid it was written under, with no direct path at all (the node
// binds no direct transport).
//
//   maker:   node scripts/two-computers-check.mjs maker --node <two_computers test binary>
//   joiner:  node scripts/two-computers-check.mjs joiner --node <two_computers test binary>
//
// The binary is built once per machine: cargo test -p seq-shell --features peers --test two_computers --no-run
// (the file is target/debug/deps/two_computers-<hash>). The maker prints a device code; carry it to the joiner's
// prompt. Both sides must print PASS. Nothing but the code and the step names is printed: no keys, no profiles.
import { spawn } from "node:child_process";
import { createInterface } from "node:readline";
import { mkdtempSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { fileURLToPath } from "node:url";

export const STEPS = ["link", "approve", "sync out", "sync back", "threads and folders", "copies", "relay-only"];

const STEP_MS = 120_000;
const POLL_MS = 400;

/** `done` becomes true before `ms` passes (the check is asked every POLL_MS, and again right away). */
export async function until(ms, done) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await done()) return true;
    await new Promise((r) => setTimeout(r, POLL_MS));
  }
  return false;
}

/** One node process: the two_computers test binary in its SEQ_TWO_PC_NODE mode, JSON lines on stdin/stdout. */
export function startNode(bin, { name, profile, relays = "public", relayOnly = true, person } = {}) {
  const child = spawn(bin, ["node_process", "--exact", "node_process", "--nocapture"], {
    env: {
      ...process.env,
      SEQ_TWO_PC_NODE: name,
      SEQUENCE_DEBUG_PROFILE: profile,
      SEQ_TWO_PC_RELAYS: relays,
      ...(person ? { SEQ_TWO_PC_PERSON: person } : {}),
      ...(relayOnly ? { SEQ_TWO_PC_RELAY_ONLY: "1" } : {}),
    },
    stdio: ["pipe", "pipe", "inherit"],
    windowsHide: true,
  });
  const lines = [];
  const waiters = new Map();
  let next = 1;
  let buf = "";
  child.stdout.setEncoding("utf8");
  child.stdout.on("data", (s) => {
    buf += s;
    for (let i = buf.indexOf("\n"); i >= 0; i = buf.indexOf("\n")) {
      const line = buf.slice(0, i).trim();
      buf = buf.slice(i + 1);
      if (!line.startsWith("{")) continue;
      lines.push(line);
      let v;
      try {
        v = JSON.parse(line);
      } catch {
        continue;
      }
      if (v.ev === undefined && v.id !== undefined && waiters.has(v.id)) {
        waiters.get(v.id)(v);
        waiters.delete(v.id);
      }
    }
  });
  const node = {
    lines,
    /** One command, its one reply (throws after `ms` silent). */
    ask(v, ms = 30_000) {
      const id = next++;
      const w = new Promise((res, rej) => {
        waiters.set(id, res);
        setTimeout(() => {
          if (waiters.delete(id)) rej(new Error(`the node never answered ${v.cmd}`));
        }, ms);
      });
      child.stdin.write(JSON.stringify({ ...v, id }) + "\n");
      return w;
    },
    /** `ask` that throws on a refused command. */
    async must(v, ms) {
      const r = await node.ask(v, ms);
      if (r.ok !== true) throw new Error(r.error || `${v.cmd} failed`);
      return r;
    },
    transcript() {
      return lines.slice(-15).join("\n");
    },
    close() {
      child.kill("SIGKILL");
    },
  };
  node.done = new Promise((res) => child.on("exit", res));
  return node;
}

/** The wall clock of one moment of the yes, for the time from the maker's yes to the joiner seeing it: the maker prints
 * `yes at`, the joiner `yes seen at`, both in ms since the epoch (subtract them, minus the two clocks' offset). */
export function stamp(what) {
  console.log(`${what} at ${Date.now()}`);
}

export async function question(text) {
  const rl = createInterface({ input: process.stdin, output: process.stdout });
  const a = await new Promise((r) => rl.question(text, r));
  rl.close();
  return a.trim();
}

/** The link-and-approve half of the run, different on each end. Returns when both machines are paired. */
async function pair(role, node, wait, code) {
  if (role === "maker") {
    const made = (await node.must({ cmd: "device_code" })).code;
    console.log(`device code (carry it to the other machine, it lives 10 minutes): ${made}`);
    const asked = await wait(async () =>
      ((await node.ask({ cmd: "devices" })).list?.waiting ?? []).length > 0,
    );
    if (!asked) return { link: "the other machine's request never arrived" };
    await node.must({ cmd: "approve" });
    stamp("yes");
    const linked = await wait(async () => (await devices(node)).length === 2);
    return linked ? { link: true, approve: true } : { approve: "the link never formed after the yes" };
  }
  code ??= await question("device code from the maker: ");
  const joined = await node.must({ cmd: "join", code }, 120_000);
  if (joined.result?.reply !== "pending") return { link: `the code did not wait for a yes: ${JSON.stringify(joined.result)}` };
  const offered = await wait(async () =>
    ((await node.ask({ cmd: "devices" })).list?.confirm ?? []).length > 0,
  );
  if (!offered) return { approve: "the maker's yes never arrived" };
  stamp("yes seen");
  await node.must({ cmd: "confirm" });
  const linked = await wait(async () => (await devices(node)).length === 2);
  return linked ? { link: true, approve: true } : { approve: "the link never formed after the yes" };
}

async function devices(node) {
  return (await node.ask({ cmd: "devices" })).list?.devices ?? [];
}

/** The whole check against one already-started node: each step name ends true or carries why it failed. */
export async function check(role, node, { stepMs = STEP_MS, code } = {}) {
  const wait = (done) => until(stepMs, done);
  const out = {};
  const up = await wait(
    async () => (await node.ask({ cmd: "status" })).status?.link === "online"
      && typeof (await node.ask({ cmd: "status" })).status?.relay === "string",
  );
  if (!up) return { link: "the node never came up on a relay" };
  Object.assign(out, await pair(role, node, wait, code));
  if (out.approve !== true) return out;
  const [mine, theirs] = role === "maker" ? ["maker", "joiner"] : ["joiner", "maker"];
  const text = `two-computers check from the ${mine}`;
  await node.must({ cmd: "remember", text });
  await node.must({ cmd: "say", text });
  // `saw` is sent only after the other machine's text and note are both here, so the other's "saw" reaching me
  // proves my text and note reached it (theirs could not be sent otherwise).
  const got = await wait(async () => {
    const heard = (await node.ask({ cmd: "heard", text: `from the ${theirs}` })).heard === true;
    const has = (await node.ask({ cmd: "has_text", text: `from the ${theirs}` })).has === true;
    return heard && has;
  });
  if (got) {
    out["sync back"] = true;
    await node.must({ cmd: "say", text: `saw from the ${mine}` });
    out["sync out"] = (await wait(async () =>
      (await node.ask({ cmd: "heard", text: `saw from the ${theirs}` })).heard === true))
      || "the other machine's acknowledgement never arrived, so my text or note may not have reached it";
  } else {
    out["sync back"] = "the other machine's text or note never arrived here";
    return out;
  }
  // The other computer's threads and folders over the env channel: the thread it just made is in its list, and its
  // shared folders list.
  await node.must({ cmd: "make_thread", title: `two-computers thread on the ${mine}` });
  out["threads and folders"] = (await wait(async () => {
    const threads = (await node.ask({ cmd: "env", method: "threads_list" })).value?.threads ?? [];
    const roots = (await node.ask({ cmd: "env", method: "dir_list" })).value?.entries ?? [];
    return threads.some((t) => t.title === `two-computers thread on the ${theirs}`) && roots.length > 0;
  })) || "the other computer's threads or folders never came over the env channel";
  // The other computer's thread reaches this one as a copy that names its owner by key, and its message keeps the uid
  // it was written under there (that computer says the uid on the link's chat).
  const made = await node.must({
    cmd: "make_thread",
    title: `two-computers copy from the ${mine}`,
    text: `one uid from the ${mine}`,
  });
  await node.must({ cmd: "say", text: `message ${made.uid} from the ${mine}` });
  const owner = (await devices(node)).find((d) => !d.this)?.key;
  out.copies = (await wait(async () => {
    const copy = await node.ask({ cmd: "copy_of", title: `two-computers copy from the ${theirs}` });
    if (!owner || copy.key !== owner) return false;
    for (const uid of copy.uids ?? []) {
      if ((await node.ask({ cmd: "heard", text: `message ${uid} from the ${theirs}` })).heard === true) return true;
    }
    return false;
  })) || "the other computer's thread never arrived here as its copy, with its key and its message's uid";
  out["relay-only"] = (await wait(async () => {
    const peers = (await node.ask({ cmd: "status" })).status?.peers ?? [];
    return peers.length > 0 && peers.every((p) => p.direct === false);
  })) || "a direct path is in use";
  // Parting: the node is killed when this returns, so stay up until the other end is done too; a last line still in
  // flight would die with it and fail the other end. Not a step: a parting that never arrives fails nothing.
  await node.must({ cmd: "say", text: `done from the ${mine}` });
  await wait(async () => (await node.ask({ cmd: "heard", text: `done from the ${theirs}` })).heard === true);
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
    console.error("usage: two-computers-check.mjs maker|joiner --node <two_computers test binary>");
    return 2;
  }
  const profile = mkdtempSync(join(tmpdir(), `seq-two-pc-${role}-`));
  const node = startNode(bin, { name: `check-${role}`, profile });
  try {
    const results = await check(role, node);
    return report(results);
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
