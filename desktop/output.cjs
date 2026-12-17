// The OS owns the list and the chooser. No renderer string becomes a command or a shell argument.
const { execFile } = require("node:child_process");
const { promisify } = require("node:util");
const { join } = require("node:path");
const run = promisify(execFile);
const mac = process.platform === "darwin";

const handlers = `
ObjC.import("AppKit");
function run(argv) {
  const urls = $.NSWorkspace.sharedWorkspace.URLsForApplicationsToOpenURL($.NSURL.fileURLWithPath(argv[0]));
  const apps = [];
  for (let i = 0; i < urls.count; i++) {
    const id = ObjC.unwrap(urls.objectAtIndex(i).path);
    const name = ObjC.unwrap($.NSFileManager.defaultManager.displayNameAtPath(id));
    apps.push({ id, name });
  }
  return JSON.stringify(apps);
}`;

// Invoke the Shell's association object, including for Store apps. Never reconstruct a registry command line.
const associations = String.raw`
Add-Type -ReferencedAssemblies System.Windows.Forms -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
using System.Windows.Forms;
[ComImport, Guid("973810AE-9599-4B88-9E4D-6EE98C9552DA"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface Handlers {
  [PreserveSig] int Next(uint count, out Handler item, out uint fetched);
}
[ComImport, Guid("F04061AC-1659-4A3F-A954-775AA57FC083"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface Handler {
  void GetName([MarshalAs(UnmanagedType.LPWStr)] out string name);
  void GetUIName([MarshalAs(UnmanagedType.LPWStr)] out string name);
  void GetIconLocation(out IntPtr path, out int index);
  void IsRecommended();
  void MakeDefault(IntPtr description);
  void Invoke(System.Runtime.InteropServices.ComTypes.IDataObject data);
}
public static class Associations {
  [DllImport("shell32.dll", CharSet=CharSet.Unicode, ExactSpelling=true, PreserveSig=false)]
  static extern void SHAssocEnumHandlers(string ext, int filter, out Handlers items);
  [StructLayout(LayoutKind.Sequential, CharSet=CharSet.Unicode)]
  struct OpenAs { public string file, type; public int flags; }
  [DllImport("shell32.dll", ExactSpelling=true)]
  static extern int SHOpenWithDialog(IntPtr owner, ref OpenAs info);
  public static object[] Run(string file, string selected) {
    if (selected == "chooser") {
      var info = new OpenAs { file = file, flags = 4 };
      SHOpenWithDialog(IntPtr.Zero, ref info);
      return null;
    }
    Handlers items;
    SHAssocEnumHandlers(System.IO.Path.GetExtension(file), 1, out items);
    var apps = new System.Collections.Generic.List<object>();
    Handler item;
    uint count;
    while (items.Next(1, out item, out count) == 0 && count == 1) {
      string id, name;
      item.GetName(out id);
      item.GetUIName(out name);
      if (String.IsNullOrEmpty(id) || String.IsNullOrEmpty(name)) continue;
      if (id == selected) {
        var data = new DataObject(DataFormats.FileDrop, new string[] { file });
        item.Invoke(data);
        return null;
      }
      apps.Add(new { id, name });
    }
    if (!String.IsNullOrEmpty(selected)) throw new Exception("Application unavailable");
    return apps.ToArray();
  }
}
'@
ConvertTo-Json -Compress -InputObject ([Associations]::Run($env:NOVA_OUTPUT, $env:NOVA_HANDLER))
`;

async function windows(path, script, id = "") {
  const exe = join(process.env.SystemRoot, "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
  return run(exe, ["-NoProfile", "-NonInteractive", "-STA", "-Command",
    "$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; " + script], {
    env: { ...process.env, NOVA_OUTPUT: path, NOVA_HANDLER: id }, windowsHide: true,
  });
}

module.exports = {
  async apps(path) {
    const result = mac ? await run("/usr/bin/osascript", ["-l", "JavaScript", "-e", handlers, path])
      : await windows(path, associations);
    return JSON.parse(result.stdout).sort((a, b) => a.name.localeCompare(b.name));
  },
  async choose() {
    if (!mac) return "chooser";
    const { filePaths } = await require("electron").dialog.showOpenDialog({
      title: "Open With", defaultPath: "/Applications", properties: ["openFile"], filters: [{ name: "Applications", extensions: ["app"] }],
    });
    return filePaths[0];
  },
  async openWith(path, id) {
    if (mac) await run("/usr/bin/open", ["-a", id, "--", path]);
    else await windows(path, associations, id);
  },
  async copyFile(path) {
    await windows(path, `
      Add-Type -AssemblyName System.Windows.Forms
      $files = New-Object System.Collections.Specialized.StringCollection
      [void]$files.Add($env:NOVA_OUTPUT)
      [System.Windows.Forms.Clipboard]::SetFileDropList($files)`);
  },
};
