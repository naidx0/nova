// Makes shaders/windows.pack: every shader a tour of the window needs, compiled. Run it on Windows after changing the kit:
//   cargo build --release --features harness && node shaders/pack.mjs <nova.exe>
import { execFileSync } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { constants, zstdCompressSync } from "node:zlib";

const exe = process.argv[2];
const dir = mkdtempSync(join(tmpdir(), "nova-shaders-"));
const raw = join(dir, "raw");
const tour = join(dir, "tour");
writeFileSync(
  tour,
  `size 1280 800 1.5
wait 3000
click #menu-Model-1
wait 400
key Escape
key Ctrl+k
wait 400
key Escape
key Ctrl+t
wait 600
hover .left .r
wait 800
wait 14000
shot done
`,
);
execFileSync(exe, ["shot", tour, "--out", dir, "--demo", "--wide"], {
  env: { ...process.env, NOVA_RECORD_SHADERS: raw, STENCIL_GPU_API: "d3d11" },
  stdio: "inherit",
});
const bytes = readFileSync(raw);
const pack = zstdCompressSync(bytes, {
  params: { [constants.ZSTD_c_compressionLevel]: 19, [constants.ZSTD_c_windowLog]: 23 },
});
writeFileSync(new URL("windows.pack", import.meta.url), pack);
rmSync(dir, { recursive: true });
console.log(`${bytes.length} bytes of shaders in ${pack.length}`);
