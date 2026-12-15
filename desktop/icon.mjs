// The app's icon files, copies of the v2 brand's Dock icon (the Orbital Aperture on its dark squircle): each size is
// rendered in Chrome from orbital-aperture-dock-dark.svg, then packed into the containers the Dock and the taskbar read.
// The macOS files hold the squircle inside Apple's icon grid, 824 of 1024 px centred on a clear canvas, so it sits at
// the size of every other app in the Dock; drawn edge to edge it read a fifth too large. Windows draws its own tile
// margin, so the .ico stays full bleed.
//
//   SEQ_CHROME=/path/to/chrome node icon.mjs
//
// Writes icons/nova.png (512, the window and the Dock), icons/nova.ico (Windows) and icons/nova.icns (the macOS bundle).
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const here = dirname(fileURLToPath(import.meta.url));
const svg = readFileSync(join(here, "../docs/design/v2/brand/orbital-aperture-dock-dark.svg")).toString("base64");
const out = join(here, "icons");
mkdirSync(out, { recursive: true });

const browser = await chromium.launch({ executablePath: process.env.SEQ_CHROME, headless: true });
// The share of the canvas the squircle fills: all of it for Windows, Apple's 824 px grid of 1024 for macOS.
const MAC_GRID = 824 / 1024;
async function render(size, fill) {
  const page = await browser.newPage({ viewport: { width: size, height: size }, deviceScaleFactor: 1 });
  const side = size * fill;
  await page.setContent(
    `<style>html,body{margin:0;background:transparent}` +
      `img{display:block;width:${side}px;height:${side}px;margin:${(size - side) / 2}px}</style>` +
      `<img src="data:image/svg+xml;base64,${svg}">`,
  );
  await page.locator("img").evaluate((img) => img.decode());
  const shot = await page.screenshot({ omitBackground: true });
  await page.close();
  return shot;
}
const sizes = [16, 24, 32, 48, 64, 128, 256, 512, 1024];
const full = {}, mac = {};
for (const size of sizes) {
  full[size] = await render(size, 1);
  mac[size] = await render(size, MAC_GRID);
}
await browser.close();

// An .ico of PNG images: a 6-byte header, one 16-byte entry per image (256 is written as 0), then the images.
function ico(png, sizes) {
  const head = Buffer.alloc(6 + 16 * sizes.length);
  head.writeUInt16LE(1, 2);
  head.writeUInt16LE(sizes.length, 4);
  let at = head.length;
  sizes.forEach((s, i) => {
    const e = 6 + 16 * i;
    head[e] = head[e + 1] = s >= 256 ? 0 : s;
    head.writeUInt16LE(1, e + 4);
    head.writeUInt16LE(32, e + 6);
    head.writeUInt32LE(png[s].length, e + 8);
    head.writeUInt32LE(at, e + 12);
    at += png[s].length;
  });
  return Buffer.concat([head, ...sizes.map((s) => png[s])]);
}

// An .icns of PNG images: "icns" and the file's length, then per image its type, its length with this header, its PNG.
function icns(png, entries) {
  const parts = entries.map(([type, s]) => {
    const head = Buffer.alloc(8);
    head.write(type, 0, "latin1");
    head.writeUInt32BE(8 + png[s].length, 4);
    return Buffer.concat([head, png[s]]);
  });
  const head = Buffer.alloc(8);
  head.write("icns", 0, "latin1");
  head.writeUInt32BE(8 + parts.reduce((n, p) => n + p.length, 0), 4);
  return Buffer.concat([head, ...parts]);
}

writeFileSync(join(out, "nova.png"), mac[512]);
writeFileSync(join(out, "nova.ico"), ico(full, [16, 24, 32, 48, 64, 128, 256]));
writeFileSync(
  join(out, "nova.icns"),
  icns(mac, [["icp4", 16], ["icp5", 32], ["ic11", 32], ["ic12", 64], ["ic07", 128], ["ic13", 256],
    ["ic08", 256], ["ic14", 512], ["ic09", 512], ["ic10", 1024]]),
);
console.log("icons/nova.png, icons/nova.ico, icons/nova.icns");
