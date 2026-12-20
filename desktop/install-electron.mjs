// Electron's downloader can lose the connection before the archive arrives. Retry only that fetch failure.
import { spawnSync } from "node:child_process";

for (let attempt = 0; attempt < 2; attempt++) {
  const result = spawnSync(process.execPath, ["node_modules/electron/install.js"], {
    encoding: "utf8", windowsHide: true, stdio: ["ignore", "inherit", "pipe"],
  });
  if (result.error) throw result.error;
  process.stderr.write(result.stderr);
  process.exitCode = result.status ?? 1;
  if (result.status === 0 || result.signal || !/^TypeError: fetch failed\r?$/m.test(result.stderr)) break;
}
