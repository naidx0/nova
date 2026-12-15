import { execFileSync } from "node:child_process";

// Every process on the machine: id, parent, name, command line, working set and private bytes.
function processes() {
  return JSON.parse(
    process.platform === "win32"
      ? execFileSync(
          "powershell.exe",
          [
            "-NoProfile",
            "-Command",
            "Get-CimInstance Win32_Process | Select-Object ProcessId,ParentProcessId,Name,CommandLine,WorkingSetSize,PrivatePageCount | ConvertTo-Json -Compress",
          ],
          { encoding: "utf8", maxBuffer: 64 << 20 },
        )
      : JSON.stringify(
          execFileSync("ps", ["-axo", "pid=,ppid=,rss=,comm="], { encoding: "utf8" })
            .trim()
            .split("\n")
            .map((l) => l.trim().split(/\s+/))
            .map(([p, pp, rss, ...name]) => ({
              ProcessId: +p,
              ParentProcessId: +pp,
              Name: name.join(" "),
              WorkingSetSize: rss * 1024,
              PrivatePageCount: rss * 1024,
            })),
        ),
  );
}
function under(root, rows) {
  const tree = new Set([root]);
  for (let grew = true; grew; ) {
    grew = false;
    for (const r of rows)
      if (tree.has(r.ParentProcessId) && !tree.has(r.ProcessId)) {
        tree.add(r.ProcessId);
        grew = true;
      }
  }
  return tree;
}
// The engine processes the app started.
export function engines(root) {
  const rows = processes();
  const tree = under(root, rows);
  return rows.filter((r) => tree.has(r.ProcessId) && /seq-bridge/i.test(r.Name)).map((r) => r.ProcessId);
}
// Every process under the Electron browser process, by name: working set and private bytes in MB.
export function memory(root) {
  const rows = processes();
  const tree = under(root, rows);
  const sum = { electron: { ws: 0, priv: 0, n: 0 }, engine: { ws: 0, priv: 0, n: 0 }, types: {} };
  for (const r of rows) {
    if (!tree.has(r.ProcessId)) continue;
    const k = /electron/i.test(r.Name) ? "electron" : /seq-bridge/i.test(r.Name) ? "engine" : null;
    if (!k) continue;
    sum[k].ws += r.WorkingSetSize / 2 ** 20;
    sum[k].priv += r.PrivatePageCount / 2 ** 20;
    sum[k].n++;
    const type = k === "engine" ? "engine" : (r.CommandLine || "").match(/--type=(\S+)/)?.[1] || "browser";
    sum.types[type] = +((sum.types[type] || 0) + r.PrivatePageCount / 2 ** 20).toFixed(1);
  }
  return sum;
}
