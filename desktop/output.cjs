// The OS owns the list and the chooser. No renderer string becomes a command or a shell argument.
const { execFile, spawn } = require("node:child_process");
const { promisify } = require("node:util");
const paths = require("node:path");
const { realpathSync } = require("node:fs");
const { homedir } = require("node:os");
const run = promisify(execFile);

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

// Enumerate only. The Shell's invocation command may differ from the executable we checked.
const associations = String.raw`
Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;

[ComImport, Guid("973810AE-9599-4B88-9E4D-6EE98C9552DA"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface Handlers {
  [PreserveSig] int Next(uint count, out Handler item, out uint fetched);
}
[ComImport, Guid("F04061AC-1659-4A3F-A954-775AA57FC083"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
interface Handler {
  void GetName([MarshalAs(UnmanagedType.LPWStr)] out string name);
  void GetUIName([MarshalAs(UnmanagedType.LPWStr)] out string name);
}
public static class Associations {
  [DllImport("shell32.dll", CharSet=CharSet.Unicode, ExactSpelling=true, PreserveSig=false)]
  static extern void SHAssocEnumHandlers(string ext, int filter, out Handlers items);
  public static object[] Run(string file) {
    Handlers items;
    SHAssocEnumHandlers(System.IO.Path.GetExtension(file), 1, out items);
    var apps = new System.Collections.Generic.List<object>();
    Handler item;
    uint count;
    while (items.Next(1, out item, out count) == 0 && count == 1) {
      string id, name;
      // A stale association can fail even while the Shell still lists other working handlers.
      try {
        item.GetName(out id);
        item.GetUIName(out name);
      } catch (COMException) {
        continue;
      }
      if (String.IsNullOrEmpty(id) || String.IsNullOrEmpty(name)) continue;
      apps.Add(new { id, name });
    }
    return apps.ToArray();
  }
}
'@
ConvertTo-Json -Compress -InputObject ([Associations]::Run($env:NOVA_OUTPUT))
`;

async function windows(path, script) {
  const exe = paths.join(process.env.SystemRoot, "System32", "WindowsPowerShell", "v1.0", "powershell.exe");
  return run(exe, ["-NoProfile", "-NonInteractive", "-STA", "-Command",
    "$ErrorActionPreference='Stop'; [Console]::OutputEncoding=[Text.Encoding]::UTF8; " + script], {
    env: { ...process.env, NOVA_OUTPUT: path }, windowsHide: true,
  });
}

// Compare both names and resolved locations. Never probe a UNC handler or a network project.
function handlerPolicy(platform, excluded, home, real = realpathSync.native, env = process.env) {
  const mac = platform === "darwin";
  const path = mac ? paths : paths.win32;
  const local = (id) => mac ? path.isAbsolute(id) : /^[a-z]:[\\/]/i.test(id);
  const installed = mac
    ? ["/Applications", "/System/Applications", path.join(home, "Applications"), "/System/Library/CoreServices",
      "/System/Volumes/Preboot/Cryptexes/App/System/Applications"]
    : [env.ProgramFiles, env["ProgramFiles(x86)"], env.SystemRoot,
      env.LOCALAPPDATA && path.join(env.LOCALAPPDATA, "Programs")].filter(local);
  const inside = (id, dir) => {
    const rel = path.relative(dir, id);
    return !path.isAbsolute(rel) && rel !== ".." && !rel.startsWith(".." + path.sep);
  };
  const blocked = new Set(excluded.filter(local));
  const installedAt = (id) => installed.some((dir) => inside(id, dir));
  for (const dir of [...blocked]) {
    try { blocked.add(real(dir)); } catch (e) {
      if (e.code !== "ENOENT" && e.code !== "ENOTDIR") throw e;
    }
  }
  return (id) => {
    if (typeof id !== "string" || !local(id) || (!mac && platform !== "win32")) return false;
    const alias = !mac && local(env.LOCALAPPDATA) && inside(id, path.join(env.LOCALAPPDATA, "Microsoft", "WindowsApps"));
    if (!alias && !installedAt(id)) return false;
    let resolved;
    try { resolved = real(id); } catch { return false; }
    const extension = mac ? /\.app$/i : /\.exe$/i;
    if (!local(resolved) || !extension.test(id) || !extension.test(resolved)) return false;
    for (const dir of blocked) if (inside(id, dir) || inside(resolved, dir)) return false;
    if (alias) return local(env.ProgramFiles) && inside(resolved, path.join(env.ProgramFiles, "WindowsApps"));
    return installedAt(resolved) && (mac || !path.relative(id, resolved));
  };
}

function native(platform, execute = run, home = homedir()) {
  const mac = platform === "darwin";
  return {
    policy: (excluded) => handlerPolicy(platform, excluded, home),
    async apps(path) {
      const result = mac ? await execute("/usr/bin/osascript", ["-l", "JavaScript", "-e", handlers, path])
        : await windows(path, associations);
      return JSON.parse(result.stdout).sort((a, b) => a.name.localeCompare(b.name));
    },
    async choose() {
      const { filePaths } = await require("electron").dialog.showOpenDialog({
        title: "Open With", defaultPath: mac ? "/Applications" : process.env.ProgramFiles,
        properties: ["openFile"], filters: [{ name: "Applications", extensions: [mac ? "app" : "exe"] }],
      });
      return filePaths[0];
    },
    async openWith(path, id) {
      if (mac) await execute("/usr/bin/open", ["-a", id, "--", path]);
      else {
        // A viewer may stay open indefinitely. Release the checked file once the process starts.
        const child = spawn(id, [path], { detached: true, stdio: "ignore" });
        await new Promise((resolve, reject) => child.once("spawn", resolve).once("error", reject));
        child.unref();
      }
    },
    async copyFile(path) {
      await windows(path, `
        Add-Type -AssemblyName System.Windows.Forms
        $files = New-Object System.Collections.Specialized.StringCollection
        [void]$files.Add($env:NOVA_OUTPUT)
        [System.Windows.Forms.Clipboard]::SetFileDropList($files)`);
    },
  };
}

module.exports = { native, handlerPolicy };
