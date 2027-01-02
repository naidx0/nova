// Lends the tab whose button was pressed to Nova, and no other. Nova says DevTools words; what is not in this list, or
// not for this tab, is refused here, whatever Nova asks for.
const NOVA = "work.nova.chrome";
const WORDS = new Set([
  "Accessibility.getFullAXTree",
  "Accessibility.getPartialAXTree",
  "DOM.getFrameOwner",
  "DOM.resolveNode",
  "DOM.setFileInputFiles",
  "DOMSnapshot.captureSnapshot",
  "Input.dispatchKeyEvent",
  "Input.dispatchMouseEvent",
  "Input.insertText",
  "Page.addScriptToEvaluateOnNewDocument",
  "Page.captureScreenshot",
  "Page.createIsolatedWorld",
  "Page.enable",
  "Page.getFrameTree",
  "Page.getLayoutMetrics",
  "Page.handleJavaScriptDialog",
  "Page.navigate",
  "Runtime.callFunctionOn",
  "Runtime.evaluate",
  "Runtime.releaseObjectGroup",
  "Target.setAutoAttach",
]);
const EVENTS = new Set([
  "Page.domContentEventFired",
  "Page.frameNavigated",
  "Page.frameStartedLoading",
  "Page.frameStoppedLoading",
  "Page.javascriptDialogClosed",
  "Page.javascriptDialogOpening",
  "Page.navigatedWithinDocument",
  "Page.windowOpen",
  "Target.attachedToTarget",
  "Target.detachedFromTarget",
]);
// Frames of the page itself. Nova cannot ask for workers or other tabs.
const FRAMES = { autoAttach: true, waitForDebuggerOnStart: false, flatten: true, filter: [{ type: "iframe" }] };

let lent = null;

chrome.action.onClicked.addListener((tab) => {
  const same = lent?.tab === tab.id;
  if (lent) end("Sharing was stopped in Chrome.");
  if (!same) begin(tab.id);
});

function begin(tab) {
  const nova = chrome.runtime.connectNative(NOVA);
  const it = { tab, nova, sessions: new Set(), attached: false };
  lent = it;
  nova.onDisconnect.addListener(() => {
    // Reading it keeps Chrome from noting an error nobody can do anything about.
    void chrome.runtime.lastError;
    if (lent !== it) return;
    end();
    if (!it.attached) says("!", "Nova isn't open. Open it and click again.");
  });
  nova.onMessage.addListener(async (word) => {
    if (lent !== it) return;
    if (word.end) return end();
    // Nova is there.
    if (word.ready) return attach(it);
    if (it.attached) nova.postMessage(await ask(it, word));
  });
}

async function attach(it) {
  try {
    await chrome.debugger.attach({ tabId: it.tab }, "1.3");
  } catch (no) {
    if (lent !== it) return;
    end();
    return says("!", `This tab can't be shared. ${no.message}`);
  }
  if (lent !== it) return void chrome.debugger.detach({ tabId: it.tab }).catch(() => {});
  it.attached = true;
  it.nova.postMessage({ lent: true });
  says("on", "Nova can use this tab. Click to stop sharing.");
}

async function ask(it, { id, method, params = {}, session }) {
  const no = (error) => ({ id, error });
  if (!WORDS.has(method)) return no("This is not lent.");
  if (session && !it.sessions.has(session)) return no("This frame is gone.");
  if (method === "Page.navigate" && !/^(https?:|about:blank$)/i.test(params.url)) return no("This address is not lent.");
  if (method === "Target.setAutoAttach") params = FRAMES;
  const target = session ? { tabId: it.tab, sessionId: session } : { tabId: it.tab };
  try {
    return { id, result: (await chrome.debugger.sendCommand(target, method, params)) ?? {} };
  } catch (failed) {
    // Chrome gives its own words as JSON.
    let why = failed.message;
    try { why = JSON.parse(why).message ?? why; } catch {}
    return no(why);
  }
}

chrome.debugger.onEvent.addListener((source, method, params) => {
  if (!lent || source.tabId !== lent.tab || !EVENTS.has(method)) return;
  if (method === "Target.attachedToTarget") lent.sessions.add(params.sessionId);
  if (method === "Target.detachedFromTarget") lent.sessions.delete(params.sessionId);
  lent.nova.postMessage({ event: method, params, session: source.sessionId });
});

// The tab was closed, or Cancel was pressed in the bar that Chrome shows.
chrome.debugger.onDetach.addListener((source, reason) => {
  if (!lent || source.tabId !== lent.tab) return;
  lent.attached = false;
  end(reason === "target_closed" ? "The tab was closed." : "Sharing was stopped in Chrome.");
});

function end(why) {
  const it = lent;
  if (!it) return;
  lent = null;
  if (it.attached) chrome.debugger.detach({ tabId: it.tab }).catch(() => {});
  try {
    if (why) it.nova.postMessage({ ended: why });
  } catch {}
  // What was said last is on its way before the line is cut.
  setTimeout(() => it.nova.disconnect(), 100);
  says("", "Share this tab with Nova");
}

function says(sign, words) {
  chrome.action.setBadgeText({ text: sign });
  chrome.action.setTitle({ title: words });
}
