// The file previews in the real app: an isolated Electron session (verify-nova's world, the fake agent CLIs, no
// network) on a project holding tests/fixtures/previews. Every file opens from Files by its type, a changed file from a
// turn's Changes list and an artifact chip open theirs, and each view is shot light and dark into
// target/proof/desktop-previews/shots. A PDF draws in the preview view over the window, so its shot is the window with
// that view's own capture laid over its place (Python with Pillow). It fails if a drawing's or a notebook's script runs,
// a far picture is fetched, or the window throws. Run: node test/previews.mjs (after npm run build and the engine build).
import { chromium } from "playwright-core";
import { spawn, execFileSync } from "node:child_process";
import { createInterface } from "node:readline";
import { once } from "node:events";
// product-copy: begin
import { makeWorld } from "../../.claude/skills/verify-nova/verify-nova.mjs";
// product-copy: end
import { cpSync, mkdtempSync, mkdirSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { delimiter, dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import assert from "node:assert/strict";
import executablePath from "electron";

const fixtures = fileURLToPath(new URL("../../tests/fixtures/previews/", import.meta.url));
const world = realpathSync(mkdtempSync(join(tmpdir(), "previews-")));
const evidence = resolve("../target/proof/desktop-previews");
rmSync(evidence, { recursive: true, force: true });
mkdirSync(join(evidence, "shots"), { recursive: true });
const project = join(world, "Studio");
const env = makeWorld({ world, evidence }, { env: [] }, fileURLToPath(import.meta.url));
env.PATH += delimiter + dirname(execFileSync(process.platform === "win32" ? "where.exe" : "which", ["git"], { encoding: "utf8" }).split(/\r?\n/)[0]);
env.GIT_CONFIG_NOSYSTEM = "1";
env.GIT_CONFIG_GLOBAL = process.platform === "win32" ? "NUL" : "/dev/null";
env.HTTP_PROXY = env.HTTPS_PROXY = "http://127.0.0.1:1";
env.NO_PROXY = "localhost,127.0.0.1";
// The project: one file of each type, a picture that is really text, and a table past the 8 MB cap.
cpSync(fixtures, project, { recursive: true });
writeFileSync(join(project, "long.ipynb"), JSON.stringify({
  cells: Array.from({ length: 201 }, (_, i) => ({ cell_type: "code", execution_count: i + 1, source: "print(" + i + ")" })),
}));
writeFileSync(join(project, "wide.csv"), "city,country" + ",".repeat(100_000) + "\nLyon,France\n");
writeFileSync(join(project, "long.jsonl"), '{"ok":true}\n'.repeat(100_000));
writeFileSync(join(project, "fake.png"), "<script>alert(1)</script>\n");
writeFileSync(join(project, "huge.csv"), ("a,b,c\n" + "1,2,3\n".repeat(1_500_000)));
const git = (...a) => execFileSync("git", a, { env, cwd: project });
git("init", "-q");
git("add", "--", ".");
git("-c", "user.name=Test", "-c", "user.email=test@example.com", "commit", "-qm", "Fixtures");

const child = spawn(executablePath, ["--disable-background-networking", "--no-proxy-server", "--remote-debugging-address=127.0.0.1", "--remote-debugging-port=0", "."], {
  env, windowsHide: true, stdio: ["ignore", "ignore", "pipe"],
});
const exited = once(child, "exit");
let app, page;
const far = [];
try {
  const lines = createInterface({ input: child.stderr });
  const url = await new Promise((done, fail) => {
    const timer = setTimeout(() => fail(Error("No browser endpoint")), 20000);
    lines.on("line", (line) => {
      const m = line.match(/DevTools listening on (ws:\/\/127\.0\.0\.1:\d+\/\S+)/);
      if (m) {
        clearTimeout(timer);
        done(m[1]);
      }
    });
  });
  app = await chromium.connectOverCDP(url);
  const context = app.contexts()[0];
  page = context.pages()[0] || (await context.waitForEvent("page", { timeout: 15000 }));
  page.setDefaultTimeout(15000);
  // No view may throw in the window while files open, close and change theme.
  const thrown = [];
  page.on("pageerror", (e) => thrown.push(e.message));
  // Nothing a file holds may reach the network: the drawing's and the notebook's far pictures included.
  // Chromium reports a load its policy blocks as a request that failed: each far one must fail that way and none may
  // be answered.
  page.on("requestfailed", (r) => /example\.invalid/.test(r.url()) && far.push(r.failure()?.errorText ?? "failed"));
  page.on("requestfinished", (r) => /example\.invalid/.test(r.url()) && far.push("answered " + r.url()));
  const call = (method, params) => page.evaluate(([m, p]) => window.nova.call(m, p), [method, params]);
  const click = (t) => page.getByTitle(t, { exact: true }).first().click();
  const btn = (t) => page.getByRole("button", { name: t, exact: true }).first().click();
  const setTheme = async (theme) => {
    await click("Account");
    await page.locator(".profileMenu").getByRole("button", { name: theme[0].toUpperCase() + theme.slice(1), exact: true }).click();
    await page.keyboard.press("Escape");
  };
  // The preview view of a PDF is a page of its own, in a browser context outside Playwright's pages: found and captured
  // over the browser's own CDP session, then laid over the window's shot at its place, by Pillow.
  const pdfShot = async () => {
    const cdp = await app.newBrowserCDPSession();
    try {
      const { targetInfos } = await cdp.send("Target.getTargets");
      const view = targetInfos.find((t) => t.type === "page" && /^file:.*\.pdf$/i.test(t.url));
      if (!view) return null;
      const { sessionId } = await cdp.send("Target.attachToTarget", { targetId: view.targetId, flatten: false });
      const data = await new Promise((done, fail) => {
        const timer = setTimeout(() => fail(Error("No capture of the PDF view")), 10000);
        cdp.on("Target.receivedMessageFromTarget", (e) => {
          if (e.sessionId !== sessionId) return;
          const m = JSON.parse(e.message);
          if (m.id !== 1) return;
          clearTimeout(timer);
          if (m.error) fail(Error(m.error.message));
          else done(m.result.data);
        });
        void cdp.send("Target.sendMessageToTarget", {
          sessionId, message: JSON.stringify({ id: 1, method: "Page.captureScreenshot", params: { format: "png" } }),
        });
      });
      await cdp.send("Target.detachFromTarget", { sessionId });
      return Buffer.from(data, "base64");
    } finally {
      await cdp.detach();
    }
  };
  const snap = async (name) => {
    for (const theme of ["light", "dark"]) {
      if ((await page.locator("html").getAttribute("data-theme")) !== theme) await setTheme(theme);
      await page.mouse.move(0, 0);
      await page.waitForTimeout(700);
      const shot = join(evidence, "shots", name + "-" + theme + ".png");
      await page.screenshot({ path: shot });
      const stage = page.locator(".pdfStage .viewport");
      const box = (await stage.count()) ? await stage.first().boundingBox() : null;
      const view = box && (await pdfShot());
      if (view) {
        const over = shot.replace(/\.png$/, ".view.png");
        writeFileSync(over, view);
        const scale = await page.evaluate(() => devicePixelRatio);
        execFileSync("python", ["-I", "-c",
          "import sys;from PIL import Image;a=Image.open(sys.argv[1]);b=Image.open(sys.argv[2]);a.paste(b,(int(sys.argv[3]),int(sys.argv[4])));a.save(sys.argv[1])",
          shot, over, String(Math.round(box.x * scale)), String(Math.round(box.y * scale))]);
        rmSync(over);
      }
    }
  };

  await page.waitForSelector("textarea");
  const { providers } = await call("models");
  const model = providers.find((p) => p.id === "claude").models[0].id;
  await call("project", { path: project, name: "Studio" });
  await call("account", { provider: "claude", label: "Studio", model });
  await click("Refresh");
  await page.locator(".setup").getByText("Studio").waitFor();

  // A turn that writes a table, a report and a picture and publishes a table: its Changes list opens the files by their
  // type, and so do its chips (the picture it wrote, the table it published).
  const at = (name) => join(project, name).replaceAll("\\", "/");
  const csv = readFileSync(join(fixtures, "cities.csv"), "utf8");
  writeFileSync(join(project, "sales.tsv"), 'Name\tRegion\tAmount\tNote\nWWWWWW\tWest\t12345\t"ok"\n');
  await page.locator("textarea").fill([
    "Add the city table, the quarterly report and the photo",
    "MCP show " + JSON.stringify({ kind: "file", data: { path: "sales.tsv" } }),
    "TOOL Write " + JSON.stringify({ file_path: at("cities.csv"), content: csv }),
    "TOOL Write " + JSON.stringify({ file_path: at("report.pdf"), content: "" }),
    "TOOL Write " + JSON.stringify({ file_path: at("photo.png"), content: "" }),
    // ASCII only: the fake CLI reads its stdin in the Windows code page, which would garble a letter like "ó".
    "MCP artifact " + JSON.stringify({ title: "Populations", kind: "csv", content: "city,population\nLisbon,545923\nGhent,265086\nPorto,231800\n" }),
  ].join("\n"));
  await click("Send");
  const changed = (name) => page.locator(".changed button.wide", { hasText: name });
  const chip = (name) => page.locator(".artifactChip", { hasText: name });
  await changed("report.pdf").waitFor({ timeout: 60000 });
  await chip("Populations").waitFor({ timeout: 60000 });
  const bench = page.locator(".bench .filePreview");
  const card = page.locator(".inlineFile").filter({ hasText: "sales.tsv" });
  for (const pane of [card, bench]) {
    if (pane === bench) await card.getByRole("button", { name: "Expand" }).click();
    const table = pane.locator(".tableGrid");
    await table.locator(".td").first().waitFor();
    assert.deepEqual(await table.locator(".td").allTextContents(), ["WWWWWW", "West", "12345", '"ok"']);
    const edges = (selector) => table.locator(selector).evaluateAll((cells) => cells.map((c) => c.getBoundingClientRect().left));
    assert.deepEqual(await edges(".th"), await edges(".td"), "headings line up with their data");
    assert.ok(await table.locator(".td").first().evaluate((c) => c.scrollWidth <= c.clientWidth || c.title === c.textContent),
      "a clipped value is readable on hover");
  }
  await click("Close preview");
  await changed("cities.csv").click();
  await page.locator(".bench .filePreview[data-kind=csv] .tableRow").first().waitFor();
  assert.equal(await page.locator(".benchHead b").innerText(), "cities.csv");
  await snap("changes-csv");
  await changed("report.pdf").click();
  await page.locator(".bench .filePreview[data-kind=pdf] .pdfStage .viewport").waitFor();
  await page.waitForTimeout(2500);
  assert.ok(await pdfShot(), "the PDF opens in the preview view");
  // Open and idle, the PDF's view stays the one it is: a reread that finds the file unchanged never rebuilds it (each
  // rebuild was a new view, about five a second, when every reread wrote a new copy).
  {
    const cdp = await app.newBrowserCDPSession();
    const made = [];
    cdp.on("Target.targetCreated", (e) => e.targetInfo.type === "page" && made.push(e.targetInfo.targetId));
    await cdp.send("Target.setDiscoverTargets", { discover: true });
    await page.waitForTimeout(300);
    const before = made.length;
    await page.waitForTimeout(3000);
    await cdp.detach();
    assert.equal(made.length - before, 0, "no new view while the PDF sits open");
  }
  await snap("changes-pdf");
  await chip("photo.png").click();
  assert.ok(await bench.locator(".pictureStage img").evaluate((i) => i.decode().then(() => i.naturalWidth > 0)));
  await snap("chip-picture");
  await chip("Populations").click();
  await page.locator(".bench .filePreview[data-kind=csv] .tableRow").first().waitFor();
  assert.equal(await bench.locator(".fileActions").count(), 0, "a published table has no file to open or show");
  await snap("chip-published-csv");
  await click("Close preview");

  // Every file from Files, by its type.
  await btn("Tools");
  await page.locator(".launchRow", { hasText: "Files" }).click();
  const files = page.locator(".benchPane[data-tool=Files]");
  const pick = (name) => files.locator("button[aria-current][title='" + name + "']").click();
  const ready = {
    image: async () => assert.ok(await files.locator(".pictureStage img").evaluate((i) => i.decode().then(() => i.naturalWidth > 0))),
    svg: async () => assert.ok(await files.locator(".pictureStage img").evaluate((i) => i.decode().then(() => i.naturalWidth > 0))),
    pdf: async () => {
      await files.locator(".pdfStage .viewport").waitFor();
      await page.waitForTimeout(2500);
    },
    media: async () => {
      const length = await files.locator(".mediaStage :is(video, audio)").evaluate((m) =>
        new Promise((done, fail) => {
          if (m.readyState >= 1) return done(m.duration);
          m.onloadedmetadata = () => done(m.duration);
          m.onerror = () => fail(Error("cannot play: " + m.error?.code));
        }));
      assert.ok(length > 0.3, "plays, " + length + " s");
    },
    table: () => files.locator(".tableRow").first().waitFor(),
    json: () => files.locator(".jsonToggle").first().waitFor(),
    jsonl: () => files.locator(".jsonlRow").first().waitFor(),
    markdown: () => files.locator(".artifactPage article").first().waitFor(),
    notebook: async () => {
      await files.locator(".nbFrame").waitFor();
      await page.waitForTimeout(500);
    },
  };
  const kinds = {
    png: "image", jpg: "image", gif: "image", webp: "image", avif: "image", bmp: "image", ico: "image", svg: "svg",
    pdf: "pdf", mp4: "media", mov: "media", webm: "media", mp3: "media", wav: "media", ogg: "media", m4a: "media",
    csv: "table", tsv: "table", json: "json", jsonl: "jsonl", md: "markdown", ipynb: "notebook",
  };
  for (const name of readdirSync(fixtures).sort()) {
    const ext = name.split(".").at(-1);
    await pick(name);
    if (kinds[ext]) await ready[kinds[ext]]();
    else await files.locator(".fileCard b").waitFor();
    await snap("files-" + name.replace(".", "-"));
  }
  // Source shows a table's text in the editor; Preview brings the table back.
  await pick("cities.csv");
  await files.getByRole("button", { name: "Source", exact: true }).click();
  await files.locator(".cm-content").waitFor();
  await files.locator(".cm-content").click();
  await page.keyboard.press("ControlOrMeta+a");
  const draft = "city,country\nLyon,France";
  await page.keyboard.insertText(draft);
  await files.getByText("Edited", { exact: true }).waitFor();
  await snap("files-cities-csv-source");
  await files.getByRole("button", { name: "Preview", exact: true }).click();
  await files.locator(".tableRow").first().waitFor();
  await files.getByRole("button", { name: "Source", exact: true }).click();
  await files.locator(".cm-content").waitFor();
  assert.equal(await files.locator(".cm-content").innerText(), draft, "Preview keeps the unsaved buffer");
  assert.ok(await files.getByRole("button", { name: "Save", exact: true }).isEnabled());
  assert.equal(readFileSync(join(project, "cities.csv"), "utf8"), csv, "toggling never saves");
  await files.getByRole("button", { name: "Preview", exact: true }).click();
  await files.locator(".tableRow").first().waitFor();
  assert.equal(await files.locator(".td").first().innerText(), "Lyon", "Preview reads the draft");
  await snap("files-cities-draft");
  // Wait for this file's notice, since the previous preview also has one.
  for (const [name, kind] of [["wide.csv", "csv"], ["long.jsonl", "jsonl"], ["long.ipynb", "notebook"]]) {
    await pick(name);
    const pane = files.locator(".filePreview[data-kind=" + kind + "]");
    await pane.getByText(/Preview truncated/).waitFor();
    if (kind === "notebook") assert.equal(await pane.locator(".nbCell").count(), 200);
    await snap("files-" + name.replace(".", "-"));
  }
  // A picture whose bytes are text is never drawn; a table past the cap is not read and says its size.
  await pick("fake.png");
  await files.getByText("That file is not the picture its name says.").waitFor();
  await snap("files-fake-png");
  await pick("huge.csv");
  await files.getByText("Too large to preview").waitFor();
  assert.ok(await files.getByRole("button", { name: "Show in folder" }).isVisible());
  await snap("files-huge-csv");
  // The drawing's and the notebook's scripts never ran, and nothing was asked of the network.
  // product-copy: begin
  assert.equal(await page.title(), "Nova");
  // product-copy: end
  // The notebook's planted far picture is asked for, so the check sees a far load at all.
  assert.ok(far.length > 0 && far.every((why) => why === "csp"), "far loads are blocked by the policy: " + far);
  assert.deepEqual(thrown, []);
  console.log("Verified file previews", evidence);
} catch (err) {
  console.error(String(err?.stack || err));
  if (page && !page.isClosed()) await page.screenshot({ path: join(evidence, "failure.png") });
  process.exitCode = 1;
} finally {
  try {
    if (page && !page.isClosed()) await page.evaluate(() => setTimeout(() => window.close(), 350));
    await app?.close();
    await Promise.race([exited, new Promise((r) => setTimeout(r, 10000))]);
  } finally {
    child.stderr.destroy();
    if (child.exitCode === null) child.kill();
    rmSync(world, { recursive: true, force: true, maxRetries: 5, retryDelay: 400 });
  }
}
