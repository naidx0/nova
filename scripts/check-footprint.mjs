#!/usr/bin/env node
// Fails when the release seqd binary is over its cap. With --app it reports the native app's size against 24 MiB and never fails on
// size (Max, Nov 24 2026: performance is the goal, not size); a missing, empty or non-file build still fails.
// Builds nothing: run `cargo build --release -p sequence-daemon` first.
// Usage: node scripts/check-footprint.mjs [path-to-seqd] [--limit BYTES]
//        node scripts/check-footprint.mjs --app [path-to-native-sequence] [--limit BYTES] [--root DIR]
// `--app` alone measures this platform's release build, native/target/release/sequence(.exe) (`cargo build --release
// --manifest-path native/Cargo.toml -p sequence`; CARGO_NATIVE_TARGET_DIR moves it).
import { statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

// Per-platform caps (ticket 285, docs/bench/seqd-cap-2026-11-08.md): the MSVC
// build's measured floor is 6,917,632 B after every stable size lever - the
// Windows-only subtree plus MSVC codegen, not bloat - while macOS and Linux
// builds meet 6 MiB. Windows gets that floor plus ~6 percent headroom.
export const SEQD_LIMIT_BYTES = 6 * 1024 * 1024; // 6 MiB, 6291456: macOS, Linux
export const SEQD_LIMIT_WIN32 = 7 * 1024 * 1024; // 7 MiB, 7340032: MSVC floor + headroom
// The native app (native/, `cargo build --release -p sequence`), ticket 1059: a hard gate. 17 MiB until Nov 22 2026, then
// 18 MiB when the v0.1.0 release build (ad5f3b03e, macOS arm64) measured 17,863,056 B. Raised to 24 MiB the same day on
// Max's call (Nov 22 2026: functionality over size, "not married to this 18 MiB cap"); the final v0.1.0 build at
// 8b765c9b1 (macOS arm64) measured 17,913,072 B, so the gate leaves room for rich preview and the like.
// iroh (peers) is linked but starts lazily, so its ~1.5 MB costs disk only for people who never pair a computer (docs/footprint.md).
export const APP_LIMIT_BYTES = 24 * 1024 * 1024; // 25165824
// Nov 24 2026: report-only. The app's size is printed with its headroom (or how far over) and the exit stays 0; an explicit
// --limit still enforces, for a one-off check. seqd keeps its hard cap: the daemon's size is idle cost.

export function seqdLimit(platform = process.platform) {
  return platform === "win32" ? SEQD_LIMIT_WIN32 : SEQD_LIMIT_BYTES;
}

export function defaultSeqdPath(root, platform = process.platform) {
  return join(root, "target", "release", platform === "win32" ? "seqd.exe" : "seqd");
}

/** This platform's release build of the native app. */
export function defaultAppPath(root, platform = process.platform, env = process.env) {
  const target = env.CARGO_NATIVE_TARGET_DIR ?? join(root, "native", "target");
  return join(target, "release", platform === "win32" ? "sequence.exe" : "sequence");
}

function kindOf(st) {
  if (st.isDirectory()) return "a folder";
  if (st.isCharacterDevice()) return "a character device";
  if (st.isBlockDevice()) return "a block device";
  if (st.isFIFO()) return "a pipe";
  if (st.isSocket()) return "a socket";
  return "a special file";
}

/** Returns { ok, size, limit, message }. A missing path, a non-regular file or a 0-byte file is not ok. */
export function checkSize(path, limit = seqdLimit()) {
  let st;
  try {
    st = statSync(path);
  } catch (e) {
    return { ok: false, size: null, limit, message: `cannot stat ${path}: ${e.code ?? e.message}` };
  }
  // A directory's own entry size says nothing about the binary inside it; a device or pipe has no size to cap.
  if (!st.isFile()) {
    const hint = st.isDirectory() ? "pass the binary inside it" : "pass the built binary";
    return { ok: false, size: null, limit, message: `${path}: is ${kindOf(st)}, not a regular file (${hint})` };
  }
  const size = st.size;
  // A 0-byte file is a failed or truncated build, and it is under any cap.
  if (size === 0) return { ok: false, size, limit, message: `${path}: 0 B, empty build output` };
  const ok = size <= limit;
  return {
    ok,
    size,
    limit,
    // The headroom is printed: Windows sat at 1.2% under the cap and nobody saw it (Nov 24 2026).
    message: `${path}: ${size} B ${ok ? "<=" : ">"} ${limit} B limit (${ok ? `${limit - size} B, ${(((limit - size) / limit) * 100).toFixed(1)}% headroom` : `${size - limit} B over`})`,
  };
}

function main(argv) {
  let root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
  let given = null;
  let path = null;
  let app = false;
  for (let i = 0; i < argv.length; i++) {
    if (argv[i] === "--limit") given = Number(argv[++i]);
    else if (argv[i] === "--app") app = true;
    else if (argv[i] === "--root") root = resolve(argv[++i]);
    else path = argv[i];
  }
  // An explicit --limit wins wherever it stands; otherwise the app's or seqd's cap.
  const limit = given ?? (app ? APP_LIMIT_BYTES : seqdLimit());
  if (!Number.isFinite(limit) || limit <= 0) {
    console.error("bad --limit");
    return 2;
  }
  const seqd = path ?? (app ? defaultAppPath(root) : defaultSeqdPath(root));
  const r = checkSize(seqd, limit);
  // The app's size is a report, not a gate, unless a limit was asked for; a build that is not there (no size) still fails.
  if (app && given === null && r.size) {
    console.log(r.ok ? r.message : `warning: ${r.message} (report only: the app size cap is not a gate, Max Nov 24 2026)`);
    return 0;
  }
  (r.ok ? console.log : console.error)(r.message);
  return r.ok ? 0 : 1;
}

if (process.argv[1] && import.meta.url === pathToFileURL(resolve(process.argv[1])).href) {
  process.exit(main(process.argv.slice(2)));
}
