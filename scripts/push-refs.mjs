// What a push makes public: the commits its refs add that no remote-tracking ref already holds. The pre-push steps
// (hk.pkl: authorship, public) read it. scripts/hooks/pre-push saves the ref lines git hands the hook and names the file
// in NOVA_PUSH_REFS; hk reserves the hook's stdin and passes on only the first ref (HK_TO_REF), which is what a hook
// installed before that file existed gives. Run by hand: HEAD.
import fs from "node:fs";

const ZERO = /^0+$/;

/** The rev-list arguments for the commits a push adds, or null when it adds none (only deletes). */
export function pushRevs(env = process.env, read = (f) => fs.readFileSync(f, "utf8")) {
  // A ref line is "<local ref> <local sha> <remote ref> <remote sha>"; a delete has a local sha of zeros.
  const tips = env.NOVA_PUSH_REFS ? read(env.NOVA_PUSH_REFS).split(/\r?\n/).filter(Boolean).map((l) => l.split(" ")[1] ?? l) : [env.HK_TO_REF || "HEAD"];
  const adds = tips.filter((t) => !ZERO.test(t));
  // `--not --remotes`: a commit any remote already holds is public already, so a later push never rescans it.
  return adds.length ? [...adds, "--not", "--remotes"] : null;
}
