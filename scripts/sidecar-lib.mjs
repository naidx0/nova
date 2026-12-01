import { join, resolve } from "node:path";
/** The cargo target dir for builds started in `root`: CARGO_TARGET_DIR (relative to `root`) when set, else <root>/target. */
export const targetDir = (root, env = process.env) => (env.CARGO_TARGET_DIR ? resolve(root, env.CARGO_TARGET_DIR) : join(resolve(root), "target"));
