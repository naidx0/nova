// What a push makes public: the commits its refs add that the remote it goes to does not hold yet. The pre-push steps
// (hk.pkl: authorship, public) read it. scripts/hooks/pre-push saves the ref lines git hands the hook in a file named by
// NOVA_PUSH_REFS, and the remote's name (the hook's $1) in NOVA_PUSH_REMOTE: hk keeps the hook's stdin and passes on
// only the first ref (HK_TO_REF). A step run from an older hook copy, which gives HK_TO_REF alone, refuses: it cannot
// see every ref. Run by hand, outside a hook: HEAD, against origin.
import { spawnSync } from "node:child_process";
import fs from "node:fs";

const ZERO = /^0+$/;
export const REINSTALL = 'cp scripts/hooks/pre-push "$(git rev-parse --git-common-dir)/hooks/pre-push"';

/** The push as { revs, tags, held }: rev-list arguments for the commits it adds, the tag objects it pushes, and the
 *  commits the remote is known to hold (its default branch and each ref's old value), whose trees are already public.
 *  null when it adds nothing (only deletes). Throws when the steps run from a hook that gives only the first ref. */
export function pushPlan({ env = process.env, cwd = process.cwd(), read = (f) => fs.readFileSync(f, "utf8") } = {}) {
  const git = (...args) => spawnSync("git", args, { cwd, encoding: "utf8", windowsHide: true });
  const has = (sha) => git("cat-file", "-e", `${sha}^{commit}`).status === 0;
  if (!env.NOVA_PUSH_REFS && env.HK_TO_REF) {
    throw new Error(`this clone's pre-push hook is an older copy that hands the steps only the first pushed ref (and skips a push from a checkout with nothing beyond origin/main): install the current one, then push again: ${REINSTALL}`);
  }
  const lines = env.NOVA_PUSH_REFS
    ? read(env.NOVA_PUSH_REFS).split(/\r?\n/).filter(Boolean).map((l) => l.split(" "))
    : [["HEAD", git("rev-parse", "HEAD").stdout.trim(), "", ""]];
  for (const l of lines) if (l.length !== 4 || !/^[0-9a-f]{40,64}$/.test(l[1]) || (l[3] && !/^[0-9a-f]{40,64}$/.test(l[3]))) throw new Error(`a pushed ref line git did not write: ${l.join(" ")}`);
  // No ref lines is git's up-to-date push: it adds nothing. A save that failed is refused by the hook itself.
  const tips = lines.map((l) => l[1]).filter((s) => !ZERO.test(s));
  if (!tips.length) return null;
  // What is read is a commit, or a tag of a commit (its message too); anything else (a blob, a tree, a tag of a tag) is
  // not read, so it is refused.
  const type = (sha) => { const r = git("cat-file", "-t", sha); if (r.status !== 0) throw new Error(`git cat-file -t ${sha}: ${r.stderr.trim()}`); return r.stdout.trim(); };
  for (const t of tips) {
    const kind = type(t);
    if (kind !== "commit" && !(kind === "tag" && /^type commit$/m.test(git("cat-file", "tag", t).stdout))) throw new Error(`a pushed ref points at a ${kind === "tag" ? "tag of something other than a commit" : kind}, which this does not read`);
  }
  // Only what the pushed remote holds is public: its tracking refs when it is a named remote (a push by URL has none),
  // and each ref's old value on it. Another remote (a private mirror) proves nothing.
  const remote = env.NOVA_PUSH_REMOTE ?? (env.NOVA_PUSH_REFS ? "" : "origin");
  const named = remote !== "" && git("remote").stdout.split("\n").includes(remote);
  const old = lines.map((l) => l[3]).filter((s) => s && !ZERO.test(s) && has(s));
  const main = named ? ["HEAD", "main"].map((b) => git("rev-parse", "-q", "--verify", `refs/remotes/${remote}/${b}^{commit}`).stdout.trim()).find(Boolean) : "";
  const tags = tips.filter((s) => type(s) === "tag");
  return { revs: [...tips, "--not", ...(named ? [`--remotes=${remote}`] : []), ...old], tags, held: [...new Set([...(main ? [main] : []), ...old])] };
}
