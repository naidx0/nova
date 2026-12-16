// Electron's electron.exe, copied to sequence.exe, still carries Electron's atom and calls itself Electron: Explorer, the
// Start menu, a pinned taskbar button and Task Manager read the executable, not the window. Stamp Nova's icon and name
// into it. The copy is unsigned anyway (docs/SIGNING.md), so Electron's signature is dropped.
import * as ResEdit from "resedit";

const ENGLISH = { lang: 1033, codepage: 1200 };

/** `exe` with every icon group replaced by the images of `ico`, and its version strings naming Nova. */
export function brandExe(exe, ico) {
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
