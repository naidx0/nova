// The small window of an extension is a page here like any other. This tells the rest of it at which page it hangs, and Nova how
// large it is. The other half: ../extension-win.js.
((front) => {
  if (top !== self) return;
  navigator.locks.request("nova-front " + JSON.stringify([front, location.href.split("#")[0]]), () => new Promise(() => {}));
  if (globalThis.chrome?.tabs) chrome.tabs.getCurrent = async (done) => done?.();
  addEventListener("DOMContentLoaded", () => {
    const { style } = document.documentElement;
    const says = () => {
      const was = [style.width, style.height];
      style.width = style.height = "max-content";
      const { width, height } = document.documentElement.getBoundingClientRect();
      [style.width, style.height] = was;
      chrome.webview.postMessage([Math.ceil(width), Math.ceil(height)]);
    };
    // Nobody sees it before it said that once, and what nobody sees is not drawn, so the observer alone would wait for ever.
    says();
    addEventListener("load", says);
    new ResizeObserver(says).observe(document.body);
    new MutationObserver(says).observe(document.body, { subtree: true, childList: true, attributes: true });
  });
})
