// The in-app update, on the host's side. The engine checks the releases feed and downloads (crates/seq-shell/src/
// update.rs: only a release whose nova.json a release key signed counts, and its archive is refused unless its size and
// SHA-256 match that manifest). Here: the notes of every release since this one, rolled up; the swap of the verified
// folder into the install once this app has quit; and the thread to reopen after it.
const { spawn } = require("node:child_process");
const { realpathSync } = require("node:fs");

/** A release version as three numbers, or null for anything else (a prerelease, a nightly, a typo). */
function semver(tag) {
  const m = /^v?(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.exec(String(tag ?? "").trim());
  return m ? m.slice(1).map(Number) : null;
}

function compare(a, b) {
  const x = semver(a),
    y = semver(b);
  if (!x || !y) throw Error("Not a release version: " + (x ? b : a));
  for (let i = 0; i < 3; i++) if (x[i] !== y[i]) return x[i] < y[i] ? -1 : 1;
  return 0;
}

const NOTES_PER_RELEASE = 6;
const plain = (s) =>
  s
    .replace(/\[([^\]]*)\]\([^)]*\)/g, "$1")
    .replace(/[*_`]/g, "")
    .replace(/\s+/g, " ")
    .trim();
const cut = (s) => (s.length > 120 ? s.slice(0, 119).trimEnd() + "…" : s);

/** A release's notes as short highlights: its bullets (a bold lead stands for its bullet), else its sentences. */
function notes(text) {
  const lines = String(text ?? "").split(/\r?\n/);
  const bullets = lines.map((l) => /^\s*[-*]\s+(.*)$/.exec(l)?.[1]).filter(Boolean);
  const items = bullets.length
    ? bullets.map((b) => /^\*\*(.+?)\*\*/.exec(b)?.[1] ?? b.split(/(?<=[.!?])\s/)[0])
    : plain(lines.filter((l) => !/^\s*#/.test(l)).join(" ")).split(/(?<=[.!?])\s+(?=[A-Z])/);
  return items
    .map((s) => cut(plain(s).replace(/[.:]$/, "")))
    .filter(Boolean)
    .slice(0, NOTES_PER_RELEASE);
}

/**
 * The engine's check (`update_check`: verified releases, newest first) against the running version: every release a
 * person skipped, newest first, each with its highlights. Null when nothing is newer or the feed was refused.
 */
function rollup(checked, current) {
  if (!checked || checked.refused || !semver(current) || !Array.isArray(checked.releases)) return null;
  const newer = checked.releases
    .filter((r) => semver(r?.version) && compare(r.version, current) > 0)
    .sort((a, b) => compare(b.version, a.version));
  if (!newer.length) return null;
  const latest = newer[0].version.replace(/^v/, "");
  return {
    current: current.replace(/^v/, ""),
    latest,
    url: "https://github.com/naidx0/nova/releases/tag/v" + latest,
    releases: newer.map((r) => ({ version: r.version.replace(/^v/, ""), notes: notes(r.notes) })),
    release: newer[0],
  };
}

/** What a whole Nova holds once unpacked, as the installers check it. */
const WHOLE = {
  win32: ["sequence.exe", "seqd.exe", "seq-bridge.exe", "resources/app/main.cjs"],
  darwin: ["Nova.app/Contents/MacOS/sequence", "Nova.app/Contents/MacOS/seq-bridge", "Nova.app/Contents/Resources/app/main.cjs"],
};

/** The parts of a whole Nova missing under `root`, as `exists` sees them; every part on a system Nova cannot update. */
function missing(platform, root, exists) {
  const want = WHOLE[platform];
  if (!want) return ["a build for this system"];
  return want.filter((p) => !exists(root + "/" + p));
}

/** Where the running app lives: the folder of sequence.exe, or the Nova.app bundle around the executable. */
function installRoot(platform, execPath) {
  const parts = execPath.split(/[\\/]/);
  if (platform === "win32") return parts.slice(0, -1).join("\\");
  if (platform === "darwin") {
    const at = parts.findLastIndex((p) => p.endsWith(".app"));
    if (at < 0) throw Error("Nova is not running from an app bundle");
    return parts.slice(0, at + 1).join("/");
  }
  throw Error("Nova does not update itself on this system yet");
}

/**
 * `s` as a PowerShell single-quoted literal. Windows PowerShell takes five characters for a single quote: ' and the
 * curly U+2018 to U+201B. Each is doubled, so none can end the literal.
 */
const psQuote = (s) => "'" + String(s).replace(/['\u2018\u2019\u201A\u201B]/g, "$&$&") + "'";

/**
 * The detached step that swaps the verified Nova in once this one has quit, then opens it again. It waits `wait` seconds
 * at most for this app and its engine pair to leave the install, and changes nothing if they have not. The old install
 * is moved aside whole, never copied over in place, and comes back if the new one does not go in complete; it is
 * removed only once the new one is in. `hidden` starts the app without a window (tests only).
 */
function swap(platform, { pid, staged, root, wait = 30, hidden = false }) {
  if (platform === "win32") {
    // A process reports its long path; an install reached by its 8.3 short name would never match it.
    try {
      root = realpathSync.native(root);
    } catch {}
    const script = [
      "$ErrorActionPreference = 'Stop'",
      `$root = [IO.Path]::GetFullPath(${psQuote(root)}).TrimEnd('\\')`,
      `$staged = ${psQuote(staged)}`,
      "$old = $root + '.old'",
      "$app = Join-Path $root 'sequence.exe'",
      // The app runs in its install folder (its shortcut's Start in) and this script inherits that working folder,
      // which keeps the folder from being moved: work from the system folder instead.
      "Set-Location -LiteralPath ([Environment]::SystemDirectory)",
      "[Environment]::CurrentDirectory = [Environment]::SystemDirectory",
      "$open = $true",
      "try {",
      // One deadline for both waits, so the whole wait stays within `wait` seconds.
      `  $until = (Get-Date).AddSeconds(${Number(wait)})`,
      `  Wait-Process -Id ${Number(pid)} -Timeout ${Number(wait)} -ErrorAction SilentlyContinue`,
      `  if (Get-Process -Id ${Number(pid)} -ErrorAction SilentlyContinue) { $open = $false; throw 'Nova is still running; the update was not installed.' }`,
      "  do {",
      "    $left = Get-Process sequence, seqd, seq-bridge -ErrorAction SilentlyContinue | Where-Object { $_.Path -and $_.Path.StartsWith($root + '\\', [StringComparison]::OrdinalIgnoreCase) }",
      "    if (-not $left) { break }",
      "    Start-Sleep -Milliseconds ([Math]::Max(0, [Math]::Min(250, ($until - (Get-Date)).TotalMilliseconds)))",
      "  } while ((Get-Date) -lt $until)",
      "  if ($left) { $open = $false; throw 'Nova is still running; the update was not installed.' }",
      // A hold on the folder that ends within the wait (a scan of the files the app let go of, a program that was
      // working there) is waited out.
      "  while ($true) {",
      "    try {",
      "      if (Test-Path -LiteralPath $old) { Remove-Item -LiteralPath $old -Recurse -Force }",
      "      Rename-Item -LiteralPath $root -NewName (Split-Path -Leaf $old)",
      "      break",
      "    } catch {",
      "      if ((Get-Date) -ge $until) { throw }",
      "      Start-Sleep -Milliseconds 250",
      "    }",
      "  }",
      "  try {",
      "    Copy-Item -LiteralPath $staged -Destination $root -Recurse -Force",
      "    $want = @(Get-ChildItem -LiteralPath $staged -Recurse -Force -File).Count",
      "    $got = @(Get-ChildItem -LiteralPath $root -Recurse -Force -File).Count",
      "    if (-not (Test-Path -LiteralPath $app) -or $got -ne $want) { throw 'The new Nova did not go in whole.' }",
      // The installer's own folder is no part of a release: its seqd.cmd keeps seqd on the person's PATH.
      "    $bin = Join-Path $old 'bin'",
      "    if ((Test-Path -LiteralPath $bin) -and -not (Test-Path -LiteralPath (Join-Path $root 'bin'))) { Copy-Item -LiteralPath $bin -Destination $root -Recurse -Force }",
      "  } catch {",
      "    $open = $false",
      "    if (Test-Path -LiteralPath $root) { Remove-Item -LiteralPath $root -Recurse -Force }",
      "    Rename-Item -LiteralPath $old -NewName (Split-Path -Leaf $root)",
      "    throw",
      "  }",
      "  Remove-Item -LiteralPath $old -Recurse -Force -ErrorAction SilentlyContinue",
      "} finally {",
      `  if ($open -and (Test-Path -LiteralPath $app)) { Start-Process -FilePath $app -WorkingDirectory ([Environment]::GetFolderPath('UserProfile'))${hidden ? " -WindowStyle Hidden" : ""}; 'opened' }`,
      "}",
    ].join("\n");
    return {
      command: "powershell.exe",
      args: ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-WindowStyle", "Hidden", "-Command", script],
    };
  }
  if (platform === "darwin") {
    // Paths go in as arguments, never into the script's text.
    const script = [
      'i=0; while kill -0 "$1" 2>/dev/null; do i=$((i+1)); [ "$i" -gt "$4" ] && exit 1; sleep 0.2; done',
      'rm -rf "$3.old" || { open "$3"; exit 1; }',
      'mv "$3" "$3.old" || { open "$3"; exit 1; }',
      // A downloaded update keeps its quarantine flag: cleared, Gatekeeper does not ask about the app again.
      'if mv "$2/Nova.app" "$3"; then xattr -dr com.apple.quarantine "$3" 2>/dev/null || true; rm -rf "$3.old"; open "$3"; exit 0; fi',
      'rm -rf "$3"; mv "$3.old" "$3" && open "$3"',
      "exit 1",
    ].join("\n");
    return {
      command: "/bin/sh",
      args: ["-c", script, "nova-update", String(Number(pid)), staged, root, String(Number(wait) * 5)],
    };
  }
  throw Error("Nova does not update itself on this system yet");
}

/** What the app reopens after an update: the thread and page that were open, and nothing else. */
function resumeState(value) {
  const thread = typeof value?.thread === "string" && /^\d{1,19}$/.test(value.thread) ? value.thread : undefined;
  const page = typeof value?.page === "string" && /^[A-Za-z ]{1,32}$/.test(value.page) ? value.page : undefined;
  return thread || page ? { thread, page } : null;
}

/**
 * Update this computer to `found`: the engine downloads and verifies it, verifies it again as it unpacks it, the unpacked
 * folder must be a whole Nova, and
 * only then is the open thread saved, the swap started and the app quit. Any failure before the swap leaves the running
 * install as it was. Every effect is handed in, so tests run it with fakes.
 */
async function install({ found, resume, platform, packaged, pid, execPath, request, exists, saveResume, launch, quit }) {
  if (!found?.release) throw Error("Nova is up to date");
  // The engine keeps the verified archive, its manifest and signature; it verifies them again and unpacks them afresh.
  const kept = await request("update_download", { release: found.release });
  if (typeof kept !== "string" || !kept) throw Error("The download did not finish; nothing was installed");
  const staged = await request("update_unpack", { path: kept, version: found.release.version });
  if (typeof staged !== "string" || !staged) throw Error("The update did not unpack; nothing was installed");
  if (missing(platform, staged, exists).length) throw Error("The download is not a whole Nova; nothing was installed");
  if (!packaged)
    throw Error("Downloaded and verified. A source run does not replace itself: install the app to update in place.");
  const plan = swap(platform, { pid, staged, root: installRoot(platform, execPath) });
  const state = resumeState(resume);
  if (state) saveResume(state);
  try {
    await launch(plan);
  } catch {
    throw Error("The update could not start; nothing was installed");
  }
  quit();
  return { version: found.latest };
}

/** One argument as a Windows program reads it from its command line (the C runtime's rules, as Node writes them). */
const winArg = (a) => (a && !/[\s"]/.test(a) ? a : '"' + a.replace(/(\\*)"/g, '$1$1\\"').replace(/(\\+)$/, "$1$1") + '"');

/**
 * Starts the swap on its own, to outlive this app. Resolves once it runs and rejects when it cannot start, so the app
 * never quits for a swap that is not there.
 */
function start({ command, args }) {
  return new Promise((started, failed) => {
    if (process.platform !== "win32") {
      const child = spawn(command, args, { detached: true, stdio: "ignore" });
      child.once("error", failed).once("spawn", () => {
        child.unref();
        started();
      });
      return;
    }
    // A detached Windows PowerShell has no console and exits without running a line, and an attached child ends with
    // the app (Node keeps it in a job that closes with the app). So an attached PowerShell, with a console of its own
    // and no window, starts the swap as a process of its own, outside that job, and returns.
    const boot = [
      "$ErrorActionPreference = 'Stop'",
      "$i = New-Object Diagnostics.ProcessStartInfo",
      "$i.FileName = " + psQuote(command),
      "$i.Arguments = " + psQuote(args.map(winArg).join(" ")),
      "$i.UseShellExecute = $false",
      "$i.CreateNoWindow = $true",
      "[void][Diagnostics.Process]::Start($i)",
    ].join("\n");
    const encoded = Buffer.from(boot, "utf16le").toString("base64");
    const child = spawn("powershell.exe", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-EncodedCommand", encoded], {
      stdio: "ignore",
      windowsHide: true,
    });
    child.once("error", failed).once("exit", (code) => (code === 0 ? started() : failed(Error("The update could not start"))));
  });
}

/** The engine's own cadence (update.rs POLL_EVERY). */
const POLL_EVERY = 4 * 60 * 60 * 1000;

/**
 * Check now and every four hours. A check asked for while one is out (the timer, or Check now) shares it; `stop`
 * clears the timer when the app quits.
 */
function poll(check, timers = globalThis, clock = Date.now) {
  let running, started;
  const begin = () => {
    started = clock();
    return check();
  };
  const now = () =>
    (running ??= new Promise((done) => done(begin())).finally(() => {
      running = undefined;
    }));
  now().catch(() => {});
  const id = timers.setInterval(() => void now().catch(() => {}), POLL_EVERY);
  id?.unref?.();
  const focus = () => clock() - started >= 15 * 60_000 ? now() : running;
  return { now, focus, stop: () => timers.clearInterval(id) };
}

/** What the window is shown of an offer: never the release's download address, digest or size. */
const offerOf = (f) => f && { current: f.current, latest: f.latest, url: f.url, releases: f.releases };

/**
 * The window's update calls. `check` waits for the check already out, so an answer sent before the window listened
 * is not lost; `refresh` is Check now; `install` updates this computer; `resume` is what to reopen after a restart.
 */
function answer(op, arg, { lastCheck, found, refresh, install, resume, version }) {
  if (op === "version") return version();
  if (op === "check") return lastCheck().then(() => offerOf(found()) ?? null);
  if (op === "refresh") return refresh();
  if (op === "install") return install(arg);
  if (op === "resume") return resume();
  throw Error("Unknown update request");
}

module.exports = {
  semver,
  compare,
  notes,
  rollup,
  missing,
  installRoot,
  swap,
  resumeState,
  install,
  start,
  poll,
  offerOf,
  answer,
};
