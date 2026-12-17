import assert from "node:assert/strict";
import { once } from "node:events";
import { readFileSync } from "node:fs";
import { createServer } from "node:http";
import { join } from "node:path";
import { setTimeout as delay } from "node:timers/promises";

export async function verifyTeach({ app, page, project, home, snap }) {
  const secret = "recorder-password-specimen";
  const opaque = "test-" + "0123456789".repeat(4);
  let holdStop;
  const stopBlocked = new Promise((resolve) => { holdStop = resolve; });
  const site = createServer((req, res) => {
    if (req.url === "/hold-stop") {
      res.setTimeout(4000, () => res.end());
      holdStop(() => res.end());
      return;
    }
    res.setHeader("Content-Type", "text/html; charset=utf-8");
    res.end(req.url.startsWith("/receipt") ? '<h1>Order accepted</h1><input id="followup">' : [
      '<h1>Orders</h1>',
      '<label>Search <input id="query"></label>',
      '<label>Password <input id="password" type="password"></label>',
      '<label>Notes <input id="notes"></label>',
      '<button id="synthetic">Synthetic click</button>',
      '<a id="next" href="/receipt?token=' + opaque + '#private">Open receipt</a>',
    ].join("\n"));
  });
  site.listen(0, "127.0.0.1");
  await once(site, "listening");
  const url = "http://127.0.0.1:" + site.address().port;
  const cdp = await app.newBrowserCDPSession();
  let sessionId, serial = 0;
  try {
    const toolbar = page.getByRole("button", { name: "Teach", exact: true });
    await toolbar.click();
    assert.equal(await toolbar.getAttribute("aria-pressed"), "true");
    const panel = page.getByRole("region", { name: "Teach browser flow" });
    const button = (name) => panel.getByRole("button", { name, exact: true });
    await button("Start recording").click();
    const share = page.getByTitle("Agents cannot inspect this preview", { exact: true });
    await share.waitFor();
    assert.equal(await share.getAttribute("aria-pressed"), "false", "Teach leaves agent access off");
    const address = page.getByRole("textbox", { name: "Address" });
    await address.fill(url);
    await address.press("Enter");
    const trace = panel.getByRole("list", { name: "Recorded steps" });
    await trace.getByText(/Navigate.*127\.0\.0\.1/).waitFor();
    let target;
    for (let i = 0; i < 50 && !target; i++) {
      const { targetInfos } = await cdp.send("Target.getTargets");
      target = targetInfos.find((info) => info.url.startsWith(url));
      if (!target) await delay(50);
    }
    assert.ok(target, "the local page is open inside the Browser");
    ({ sessionId } = await cdp.send("Target.attachToTarget", { targetId: target.targetId, flatten: false }));
    async function command(method, params = {}) {
      const id = ++serial;
      const answer = new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
          cdp.off("Target.receivedMessageFromTarget", receive);
          reject(Error("No preview reply for " + method));
        }, 5000);
        function receive(event) {
          if (event.sessionId !== sessionId) return;
          const message = JSON.parse(event.message);
          if (message.id !== id) return;
          clearTimeout(timer);
          cdp.off("Target.receivedMessageFromTarget", receive);
          if (message.error || message.result?.exceptionDetails) reject(Error("Preview failed " + method));
          else resolve(message.result);
        }
        cdp.on("Target.receivedMessageFromTarget", receive);
      });
      await cdp.send("Target.sendMessageToTarget", { sessionId, message: JSON.stringify({ id, method, params }) });
      return await answer;
    }
    const evaluate = async (expression) => (await command("Runtime.evaluate", { expression, returnByValue: true })).result.value;
    // product-copy: begin
    assert.deepEqual(await evaluate("[typeof window.nova, typeof window.require, typeof window.process]"),
      ["undefined", "undefined", "undefined"], "the recorder exposes no privileged page API");
    // product-copy: end
    const type = async (selector, text) => {
      await evaluate("document.querySelector(" + JSON.stringify(selector) + ").focus()");
      await command("Input.insertText", { text });
    };
    await evaluate('document.querySelector("#synthetic").click()');
    await type("#query", "weekly report");
    await evaluate('document.querySelector("#query").value = "page replacement"');
    await command("Input.dispatchKeyEvent", { type: "keyDown", key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 });
    await command("Input.dispatchKeyEvent", { type: "keyUp", key: "Tab", code: "Tab", windowsVirtualKeyCode: 9 });
    await type("#password", secret);
    await type("#notes", opaque);
    const [x, y] = await evaluate('(() => { const r = document.querySelector("#next").getBoundingClientRect(); return [r.x + r.width / 2, r.y + r.height / 2]; })()');
    for (const event of ["mousePressed", "mouseReleased"]) {
      await command("Input.dispatchMouseEvent", { type: event, x, y, button: "left", clickCount: 1 });
    }
    await trace.getByText(/Navigate.*\/receipt/).waitFor();
    await type("#followup", "ready for review");
    assert.equal(await trace.getByText(/ready for review/).count(), 0, "the last fill is buffered");
    const blocked = evaluate('(() => { const req = new XMLHttpRequest(); req.open("GET", "/hold-stop", false); req.send(); })()');
    const release = await Promise.race([stopBlocked, blocked.then(() => {
      throw Error("The preview did not wait for the Stop fixture");
    })]);
    const stop = button("Stop recording");
    try {
      await stop.click({ timeout: 3000 });
      // Keep the preview busy past the old Stop deadline, with the last fill still buffered.
      await delay(750);
      assert.ok(await stop.isDisabled({ timeout: 1000 }), "Stop stays pending until the preview flushes");
    } finally {
      release();
      await blocked;
    }
    await button("Start recording").waitFor();
    const captured = await trace.getByRole("listitem").allTextContents();
    assert.equal(captured.filter((step) => step.startsWith("Click")).length, 1, "the synthetic click is excluded");
    assert.equal(captured.filter((step) => step.includes("weekly report")).length, 1, "Tab does not duplicate a fill");
    assert.equal(captured.filter((step) => step.includes("ready for review")).length, 1, "Stop flushes the final fill once");
    assert.ok(captured.every((step) => !step.includes("page replacement")), "page edits after input never enter the trace");
    assert.equal(await address.inputValue(), url + "/receipt");
    assert.match(captured.join("\n"), /weekly report[\s\S]*Press Tab[\s\S]*required value[\s\S]*required value[\s\S]*\/receipt[\s\S]*ready for review/);
    assert.ok(captured.every((step) => !step.includes(secret) && !step.includes(opaque) && !step.includes("#private")));
    await trace.getByRole("button", { name: "Edit label for step 1", exact: true }).click();
    await panel.getByLabel("Step label").fill("Orders homepage");
    await button("Save label").click();
    await button("Add assertion").click();
    await panel.getByLabel("Expected page text").fill("Order accepted");
    await button("Add to trace").click();
    await button("Counterexample").click();
    await panel.getByLabel("What went wrong").fill("Opened inventory");
    await panel.getByLabel("What should happen instead").fill("Open orders");
    await button("Add to trace").click();
    await panel.getByLabel("Skill name").fill("check-order");
    await panel.getByLabel("When to use it").fill("Use when checking an order.");
    await panel.getByText("Preview SKILL.md", { exact: true }).click();
    const markdown = await panel.locator("pre").textContent();
    assert.match(markdown, /Orders homepage[\s\S]+## Verification[\s\S]+Order accepted[\s\S]+## Do NOT \/ Counterexample[\s\S]+Opened inventory[\s\S]+Open orders/);
    await button("Save skill").click();
    const status = panel.getByRole("status");
    await status.waitFor();
    assert.match(await status.innerText(), /Saved check-order/);
    assert.equal(readFileSync(join(home, ".claude", "skills", "check-order", "SKILL.md"), "utf8"), markdown);
    await button("Save project rule").click();
    await status.waitFor();
    assert.match(await status.innerText(), /Saved to the project/);
    assert.match(readFileSync(join(project, "AGENTS.md"), "utf8"), /## Browser flow: check-order/);
    await panel.getByText("Preview SKILL.md", { exact: true }).click();
    await panel.evaluate((node) => node.scrollTop = 0);
    await snap("browser-teach");
    await toolbar.click();
  } finally {
    if (sessionId) await cdp.send("Target.detachFromTarget", { sessionId }).catch(() => {});
    await cdp.detach();
    await new Promise((resolve) => site.close(resolve));
  }
}
