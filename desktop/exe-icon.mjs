// Electron's electron.exe, copied to sequence.exe, still carries Electron's atom and calls itself Electron: Explorer, the
// Start menu, a pinned taskbar button and Task Manager read the executable, not the window. Stamp Nova's icon and name
// into it. The copy is unsigned anyway (docs/SIGNING.md), so Electron's signature is dropped.
import * as ResEdit from "resedit";

const ENGLISH = { lang: 1033, codepage: 1200 };

const PNG = Buffer.from([0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a]);

function validPng(image) {
  if (image.length < 33 || !image.subarray(0, 8).equals(PNG)) return false;
  let pos = 8;
  let hasIhdr = false;
  let hasIend = false;
  while (pos + 12 <= image.length) {
    const len = image.readUInt32BE(pos);
    const type = image.toString("ascii", pos + 4, pos + 8);
    const next = pos + 12 + len;
    if (next > image.length) return false;
    if (!hasIhdr) {
      if (type !== "IHDR" || len !== 13) return false;
      if (image.readUInt32BE(pos + 8) === 0 || image.readUInt32BE(pos + 12) === 0) return false;
      hasIhdr = true;
    }
    if (type === "IEND") {
      hasIend = len === 0 && next === image.length;
      break;
    }
    pos = next;
  }
  return hasIhdr && hasIend;
}

function validBmp(image) {
  if (image.length <= 40 || image.readUInt32LE(0) !== 40) return false;
  const width = image.readInt32LE(4);
  const height = image.readInt32LE(8);
  const planes = image.readUInt16LE(12);
  const bpp = image.readUInt16LE(14);
  return width > 0 && height !== 0 && planes === 1 && [1, 4, 8, 16, 24, 32].includes(bpp);
}

/** Throws unless `ico` is an icon file whose every image lies inside it and is a complete PNG or DIB bitmap. */
function checkIco(ico) {
  const b = Buffer.from(ico.buffer ?? ico, ico.byteOffset ?? 0, ico.byteLength);
  const bad = (why) => { throw Error(`not a usable .ico: ${why}`); };
  if (b.length < 6 || b.readUInt16LE(0) !== 0 || b.readUInt16LE(2) !== 1) bad("no icon header");
  const count = b.readUInt16LE(4);
  if (count === 0) bad("no images");
  if (b.length < 6 + 16 * count) bad("shorter than its directory");
  for (let i = 0; i < count; i++) {
    const size = b.readUInt32LE(6 + 16 * i + 8);
    const at = b.readUInt32LE(6 + 16 * i + 12);
    if (size === 0 || at < 6 + 16 * count || at + size > b.length) bad(`image ${i} lies outside the file`);
    const image = b.subarray(at, at + size);
    if (!(validPng(image) || validBmp(image))) bad(`image ${i} is neither a complete PNG nor bitmap`);
  }
}

/** `exe` with every icon group replaced by the images of `ico`, and its version strings naming Nova. */
export function brandExe(exe, ico) {
  checkIco(ico);
  const pe = ResEdit.NtExecutable.from(exe, { ignoreCert: true });
  const res = ResEdit.NtExecutableResource.from(pe);
  const images = ResEdit.Data.IconFile.from(ico).icons.map((i) => i.data);
  const groups = ResEdit.Resource.IconGroupEntry.fromEntries(res.entries);
  for (const { id, lang } of groups.length ? groups : [{ id: 1, lang: ENGLISH.lang }])
    ResEdit.Resource.IconGroupEntry.replaceIconsForResource(res.entries, id, lang, images);
  const versions = ResEdit.Resource.VersionInfo.fromEntries(res.entries);
  if (!versions.length) versions.push(ResEdit.Resource.VersionInfo.createEmpty());
  for (const v of versions) {
    const langs = v.getAllLanguagesForStringValues();
    for (const l of langs.length ? langs : [ENGLISH])
      v.setStringValues(l, {
        FileDescription: "Nova",
        ProductName: "Nova",
        InternalName: "sequence",
        OriginalFilename: "sequence.exe",
      });
    v.outputToResourceEntries(res.entries);
  }
  res.outputResource(pe);
  return Buffer.from(pe.generate());
}
