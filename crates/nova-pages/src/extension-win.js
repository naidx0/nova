// Stands first in the worker, the scripts and the pages of every extension of Chrome that Nova unpacks. The engine of Windows has
// what they count on, but each page there is a window of its own, all of them in front. Why each part: docs/proof/extensions.md.
((chrome) => {
  // Its settings would open in a window of Edge.
  if (chrome?.runtime?.openOptionsPage) chrome.runtime.openOptionsPage = async (done) => {
    const { options_ui, options_page } = chrome.runtime.getManifest();
    await chrome.tabs.create({ url: options_ui?.page ?? options_page });
    done?.();
  };
  // Its small window is a tab for the engine. In Chrome it is none, and many tell by that who speaks to them.
  const manifest = chrome?.runtime?.getManifest?.() ?? {};
  const { default_popup } = manifest.action ?? manifest.browser_action ?? {};
  const small = default_popup && chrome.runtime.getURL(default_popup);
  const from = (it) => {
    if (!small || it?.url?.split("#")[0] !== small || !it.tab) return it;
    const { tab, ...rest } = it;
    return rest;
  };
  const wraps = (event, wrap) => {
    if (!event) return;
    const own = new WeakMap(), [add, remove, has] = ["addListener", "removeListener", "hasListener"].map((it) => event[it].bind(event));
    event.addListener = (does, ...more) => {
      if (!own.has(does)) own.set(does, wrap(does));
      add(own.get(does), ...more);
    };
    event.removeListener = (does) => remove(own.get(does) ?? does);
    event.hasListener = (does) => has(own.get(does) ?? does);
  };
  wraps(chrome?.runtime?.onMessage, (does) => (what, who, say) => does(what, from(who), say));
  wraps(chrome?.runtime?.onConnect, (does) => (port) => {
    const who = from(port.sender);
    if (who !== port.sender) Object.defineProperty(port, "sender", { value: who });
    return does(port);
  });
  if (!chrome?.tabs) return;
  const { tabs } = chrome, ask = tabs.query.bind(tabs);
  // While its small window is open, that holds a lock with the address of the page at which the person pressed, and its own.
  const held = async () => {
    const all = (await navigator.locks.query()).held.find((it) => it.name.startsWith("nova-front "));
    return all ? JSON.parse(all.name.slice(11)) : [];
  };
  const bare = (url) => url?.split("#")[0];
  tabs.query = (what, done) => {
    const get = async () => {
      const [[front, small], all] = await Promise.all([held(), ask(what.active ? {} : what)]);
      const others = all.filter((it) => !small || bare(it.url) !== small);
      if (!what.active) return others;
      // Else the one that they saw last, and of two that are the same as well.
      const there = [others.filter((it) => it.url === front), others.filter((it) => !it.url?.startsWith(location.origin)), others].find((all) => all.length);
      return (there ?? []).sort((a, b) => b.lastAccessed - a.lastAccessed).slice(0, 1);
    };
    return done ? void get().then(done) : get();
  };
})(globalThis.chrome);
