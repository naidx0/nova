// Makes shaders/windows.pack: every shader a tour of the real window needs, compiled. Run it on Windows after changing
// the kit; it opens a window for half a minute:
//   cargo build --release --features harness && node shaders/pack.mjs <nova.exe>
import { spawn } from "node:child_process";
import { mkdtempSync, readFileSync, rmSync, statSync, writeFileSync } from "node:fs";
import { connect } from "node:net";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { createInterface } from "node:readline";
import { setTimeout as sleep } from "node:timers/promises";
import { constants, zstdCompressSync } from "node:zlib";

const PORT = 47412;
const TOUR = [
  "click .mod", "key Escape", "key Meta+k", "key Escape", "click .ticks", "click .ags", "click .do", "click .do",
  "hover button[id=row-drafts]", "key Meta+t", "key Escape", "click button[id=row-uploads]", "click button[id=row-cart]", "resize 760 640",
];

const dir = mkdtempSync(join(tmpdir(), "nova-shaders-"));
const raw = join(dir, "raw");
const app = spawn(process.argv[2], ["--control", String(PORT), "--demo", "--wide"], {
  env: { ...process.env, NOVA_RECORD_SHADERS: raw, STENCIL_GPU_API: "d3d11", SEQUENCE_DEBUG_PROFILE: dir },
  stdio: "inherit",
});
try {
  const socket = await reach();
  const replies = createInterface({ input: socket })[Symbol.asyncIterator]();
  for (const step of TOUR) {
    socket.write(`${step}\n`);
    console.log(step, (await replies.next()).value);
    await sleep(700);
  }
  // The kit goes on compiling what later frames could need; done is when nothing more came for a while.
  for (let size = -1; size !== statSync(raw).size; await sleep(5000)) size = statSync(raw).size;
  socket.end();
} finally {
  app.kill();
  await new Promise((done) => (app.exitCode === null && app.signalCode === null ? app.once("exit", done) : done()));
}
const bytes = readFileSync(raw);
const pack = zstdCompressSync(bytes, {
  params: { [constants.ZSTD_c_compressionLevel]: 19, [constants.ZSTD_c_windowLog]: 23 },
});
writeFileSync(new URL("windows.pack", import.meta.url), pack);
rmSync(dir, { recursive: true, maxRetries: 5 });
console.log(`${bytes.length} bytes of shaders in ${pack.length}`);

/** The window's control port, open once the window is. */
async function reach() {
  for (let tries = 0; tries < 240; tries++) {
    const socket = connect(PORT, "127.0.0.1");
    const open = await new Promise((done) => socket.once("connect", () => done(true)).once("error", () => done(false)));
    if (open) return socket;
    await sleep(250);
  }
  throw new Error("the window did not open its control port");
}
