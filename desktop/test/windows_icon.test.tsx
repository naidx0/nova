// The desktop app on Windows never wears Electron's icon: the .ico holds every size Windows asks for, the packaged
// sequence.exe carries it (Explorer, the Start menu, a pinned taskbar button and Alt+Tab read the executable's own
// icon), the window and the taskbar group are the app's own, and the installer's shortcut points at its icon.
import assert from "node:assert/strict";
import test from "node:test";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { createRequire } from "node:module";
import * as ResEdit from "resedit";
import { brandExe } from "../exe-icon.mjs";

const desktop = join(dirname(fileURLToPath(import.meta.url)), "..");
// product-copy: begin
const APP_NAME = "Nova";
const ICO_FILE = "nova.ico";
const ICO_REGEX = /if \(win\)[\s\S]*brandExe\(readFileSync\(exe\), readFileSync\(join\(src, "icons", "nova\.ico"\)\)\)/;
const SHORTCUT_ICO = "'resources\\app\\icons\\nova.ico'";
// product-copy: end
const ico = readFileSync(join(desktop, "icons", ICO_FILE));
const SIZES = [16, 24, 32, 48, 64, 128, 256];

/** Each image of an .ico: its directory entry's width and height (0 means 256) and its PNG's own IHDR size. */
function icoImages(bytes: Buffer) {
  assert.equal(bytes.readUInt16LE(0), 0, "reserved");
  assert.equal(bytes.readUInt16LE(2), 1, "type 1 is an icon");
  return Array.from({ length: bytes.readUInt16LE(4) }, (_, i) => {
    const e = 6 + 16 * i;
    const size = bytes.readUInt32LE(e + 8);
    const at = bytes.readUInt32LE(e + 12);
    const png = bytes.subarray(at, at + size);
    assert.equal(png.length, size, "the image lies inside the file");
    assert.deepEqual([...png.subarray(0, 8)], [0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a], "a PNG image");
    return { width: bytes[e] || 256, height: bytes[e + 1] || 256, png: [png.readUInt32BE(16), png.readUInt32BE(20)] };
  });
}

/** The icon groups and the version strings an executable carries. */
function resources(exe: Uint8Array) {
  const res = ResEdit.NtExecutableResource.from(ResEdit.NtExecutable.from(exe, { ignoreCert: true }));
  const groups = ResEdit.Resource.IconGroupEntry.fromEntries(res.entries);
  const strings = ResEdit.Resource.VersionInfo.fromEntries(res.entries).flatMap((v) =>
    v.getAllLanguagesForStringValues().map((l) => v.getStringValues(l)),
  );
  return { groups, strings };
}

test("the shipped .ico holds the Orbital Aperture at every size Windows draws, 16 to 256", () => {
  const images = icoImages(ico);
  assert.deepEqual(images.map((i) => i.width), SIZES);
  for (const i of images) assert.deepEqual([i.height, ...i.png], [i.width, i.width, i.width], `${i.width} px is square`);
});

test("an executable stamped with the shipped .ico carries only the app's icon and name", () => {
  const stamped = brandExe(ResEdit.NtExecutable.createEmpty().generate(), ico);
  const { groups, strings } = resources(stamped);
  assert.equal(groups.length, 1);
  assert.deepEqual(groups[0].icons.map((i) => i.width || 256), SIZES);
  assert.equal(strings.length, 1);
  assert.equal(strings[0].FileDescription, APP_NAME);
  assert.equal(strings[0].ProductName, APP_NAME);
});

test("a malformed or empty .ico fails the stamp instead of leaving an executable with no icon", () => {
  const exe = ResEdit.NtExecutable.createEmpty().generate();
  const header = (count: number, type = 1) => {
    const b = Buffer.alloc(6);
    b.writeUInt16LE(type, 2);
    b.writeUInt16LE(count, 4);
    return b;
  };
  /** An .ico of one entry claiming `size` bytes at `offset`, followed by `image`. */
  const one = (image: Buffer, size = image.length, offset = 22) => {
    const e = Buffer.alloc(16);
    e[0] = e[1] = 16;
    e.writeUInt16LE(1, 4);
    e.writeUInt16LE(32, 6);
    e.writeUInt32LE(size, 8);
    e.writeUInt32LE(offset, 12);
    return Buffer.concat([header(1), e, image]);
  };
  const png = icoImages(ico)[0];
  const firstPng = ico.subarray(ico.readUInt32LE(18), ico.readUInt32LE(18) + ico.readUInt32LE(14));
  assert.equal(firstPng.readUInt32BE(16), png.width, "a control: the first image of the shipped .ico");
  assert.ok(brandExe(exe, one(firstPng)).length > 0, "a control: one good image stamps");
  const pngSigOnly = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);
  const bmpHeaderOnly = Buffer.alloc(40);
  bmpHeaderOnly.writeUInt32LE(40, 0);
  bmpHeaderOnly.writeInt32LE(16, 4);
  bmpHeaderOnly.writeInt32LE(32, 8);
  bmpHeaderOnly.writeUInt16LE(1, 12);
  bmpHeaderOnly.writeUInt16LE(32, 14);
  for (const [why, bad] of [
    ["no images", header(0)],
    ["not an icon", Buffer.concat([header(1, 2), Buffer.alloc(16)])],
    ["shorter than its directory", header(3)],
    ["an empty image", one(Buffer.alloc(0))],
    ["an image past the end", one(firstPng, firstPng.length + 10)],
    ["neither PNG nor bitmap", one(Buffer.from("not an image at all"))],
    ["PNG signature with no chunks", one(pngSigOnly)],
    ["truncated PNG missing IEND", one(firstPng.subarray(0, firstPng.length - 4))],
    ["truncated BMP header with no pixel data", one(bmpHeaderOnly)],
    ["empty bytes", Buffer.alloc(0)],
  ] as const)
    assert.throws(() => brandExe(exe, bad), /\.ico/, why);
});

// Electron's own electron.exe, which package.mjs copies to sequence.exe. Electron 43 downloads it on first use, so the
// Windows CI job installs it before the tests and this test must see it there; elsewhere it may be absent.
const electronExe = join(dirname(createRequire(import.meta.url).resolve("electron")), "dist", "electron.exe");
const requireElectron = Boolean(process.env.CI) && process.platform === "win32";
test("Windows CI has Electron's real electron.exe to stamp", { skip: !requireElectron && "only Windows CI must have it" }, () => {
  assert.ok(existsSync(electronExe), `${electronExe} is missing: run node node_modules/electron/install.js`);
});
test("Electron's electron.exe loses its atom and its name once stamped", { skip: !requireElectron && !existsSync(electronExe) && "no electron.exe here" }, () => {
  const before = resources(readFileSync(electronExe));
  assert.ok(before.strings.some((s) => s.ProductName === "Electron"), "a control: the copy starts as Electron");
  const { groups, strings } = resources(brandExe(readFileSync(electronExe), ico));
  assert.deepEqual(groups.map((g) => [g.id, g.lang]), before.groups.map((g) => [g.id, g.lang]), "the same group, replaced");
  for (const g of groups) assert.deepEqual(g.icons.map((i) => i.width || 256), SIZES);
  assert.ok(strings.length > 0);
  for (const s of strings) {
    assert.equal(s.FileDescription, APP_NAME);
    assert.equal(s.ProductName, APP_NAME);
    assert.equal(s.OriginalFilename, "sequence.exe");
  }
});

test("package.mjs stamps sequence.exe on Windows and ships the icons main.cjs loads", () => {
  const pack = readFileSync(join(desktop, "package.mjs"), "utf8");
  assert.match(pack, /import \{ brandExe \} from "\.\/exe-icon\.mjs";/);
  assert.match(pack, ICO_REGEX);
  assert.ok(pack.indexOf("brandExe(") > pack.indexOf('join(bin, "sequence" + suffix)'), "stamps the renamed copy");
  assert.match(pack, /for \(const f of \[[^\]]*"icons"/, "the icons travel with main.cjs");
});

test("main.cjs gives the window an icon that exists, and Windows a taskbar identity of its own", () => {
  const main = readFileSync(join(desktop, "main.cjs"), "utf8");
  const icon = /const appIcon = join\(__dirname, "icons", process\.platform === "win32" \? "([^"]+)" : "([^"]+)"\);/.exec(main);
  assert.ok(icon, "appIcon names a file per platform");
  for (const f of icon.slice(1)) assert.ok(existsSync(join(desktop, "icons", f)), `icons/${f} exists`);
  assert.match(main, /new BrowserWindow\(\{[\s\S]*?icon: appIcon,/);
  // The installer's data folder and the macOS bundle use the same id, so every surface names one app.
  const aumid = main.indexOf('app.setAppUserModelId("app.sequence.next")');
  assert.ok(aumid > 0, "Windows groups the app's windows under its own id, not Electron's");
  assert.ok(aumid < main.indexOf(".whenReady()"), "before the first window");
  const ps1 = readFileSync(join(desktop, "..", "scripts", "install.ps1"), "utf8");
  assert.ok(ps1.includes("$id = 'app.sequence.next'"));
  // scripts/install-ps1.test.mjs installs a build and reads the shortcut's icon back.
  assert.ok(ps1.includes(SHORTCUT_ICO), "the Start menu shortcut wears the .ico package.mjs ships");
});
