// The app's icon files, copies of the brand's one app icon (site/scripts/make-icon.mjs draws it): each size is rendered
// in Chrome from nova-icon-day.svg, then packed into the containers the Dock and the taskbar read.
//
//   SEQ_CHROME=/path/to/chrome node icon.mjs
//
// Writes icons/nova.png (512, the window and the Dock), icons/nova.ico (Windows) and icons/nova.icns (the macOS bundle).
import { readFileSync, writeFileSync, mkdirSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { chromium } from "playwright-core";

const here = dirname(fileURLToPath(import.meta.url));
const svg = readFileSync(join(here, "../docs/brand/concepts/good-company/logo/nova-icon-day.svg")).toString("base64");
const out = join(here, "icons");
mkdirSync(out, { recursive: true });

const browser = await chromium.launch({ executablePath: process.env.SEQ_CHROME, headless: true });
const png = {};
for (const size of [16, 24, 32, 48, 64, 128, 256, 512, 1024]) {
  const page = await browser.newPage({ viewport: { width: size, height: size }, deviceScaleFactor: 1 });
  await page.setContent(
    `<style>html,body{margin:0;background:transparent}img{display:block;width:${size}px;height:${size}px}</style>` +
      `<img src="data:image/svg+xml;base64,${svg}">`,
  );
  await page.locator("img").evaluate((img) => img.decode());
  png[size] = await page.screenshot({ omitBackground: true });
  await page.close();
}
await browser.close();

// An .ico of PNG images: a 6-byte header, one 16-byte entry per image (256 is written as 0), then the images.
function ico(sizes) {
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
function icns(entries) {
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

writeFileSync(join(out, "nova.png"), png[512]);
writeFileSync(join(out, "nova.ico"), ico([16, 24, 32, 48, 64, 128, 256]));
writeFileSync(
  join(out, "nova.icns"),
  icns([["icp4", 16], ["icp5", 32], ["ic11", 32], ["ic12", 64], ["ic07", 128], ["ic13", 256],
    ["ic08", 256], ["ic14", 512], ["ic09", 512], ["ic10", 1024]]),
);
console.log("icons/nova.png, icons/nova.ico, icons/nova.icns");
