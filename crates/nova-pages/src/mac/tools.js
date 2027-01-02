// Answers in Nova's own corner what `hand.rs` and `look.rs` ask of a browser. The system's engine has no DevTools, so the
// page is read from here: its frames, its layout, and what a screen reader would say of it, in the shapes of DevTools.
(() => {
  if (globalThis.novaTool) return;
  const post = (what) => webkit.messageHandlers.nova.postMessage(JSON.stringify(what));

  // One document of a frame. A new one in the same frame has another number.
  const doc = Math.floor(Math.random() * 2 ** 31) + 1;
  const hello = () => post({ doc });
  hello();
  // One that the engine kept whole and shows again. While that sleeps the engine keeps where each column of it stands, and not
  // where the page does.
  let stood = [0, 0];
  addEventListener("pagehide", () => { stood = [scrollX, scrollY]; });
  addEventListener("pageshow", (e) => {
    if (!e.persisted) return;
    hello();
    scrollTo({ left: stood[0], top: stood[1], behavior: "instant" });
  });
  // An agent goes on when the words are there. Pictures, advertisements and counters may come late or never, and so may a
  // script in the middle of the page.
  if (window === top) {
    const ready = () => post({ ready: true });
    addEventListener("DOMContentLoaded", ready, { once: true });
    setTimeout(() => document.readyState === "loading" && line(document.body?.innerText) && ready(), 3000);
  }

  // Numbers for nodes, for as long as they live, and things that a step holds. A number says which document it is of.
  const numbers = new WeakMap(), nodes = new Map(), held = new Map();
  let last = doc * 2 ** 20;
  const number = (node) => {
    let n = numbers.get(node);
    if (!n) numbers.set(node, n = ++last), nodes.set(n, new WeakRef(node));
    return n;
  };
  const hold = (thing) => { const id = `${doc}:${++last}`; held.set(id, thing); return id; };

  // Frames. The one around asks each of its own. What a frame says goes by Nova and never through the page, which could hear
  // it: a frame of the same site is read from here, and only one of another site is asked with a word that says nothing.
  const waits = new Map(), silent = new WeakSet();
  addEventListener("message", (e) => {
    const { nova, ask } = e.data ?? {};
    if (!ask || !nova || e.source !== parent || parent === window) return;
    e.stopImmediatePropagation();
    tree().then((frame) => post({ inside: ask, of: nova, frame }));
  }, true);
  const told = (ask, frame) => {
    const wait = waits.get(ask);
    if (!wait) return;
    silent.delete(wait.from);
    wait.done(frame);
  };
  const each = function* (root) {
    for (const el of root.querySelectorAll("*")) {
      yield el;
      if (el.shadowRoot) yield* each(el.shadowRoot);
    }
  };
  // The document there, where it is of the same site.
  const seen = (from) => { try { return from.document } catch { return null } };
  // What was to come has not: only the engine's own empty page can be seen from here.
  const empty = (from, src) => seen(from)?.URL === "about:blank" && /^https?:/.test(src);
  // Each window in this document with what holds it. An embed does not say which one is its own. So it has one only where there
  // is no other embed and no other window without a holder: a press that is meant for one may never land in another.
  const holders = () => {
    const all = [...each(document)].filter((el) => /^(i?frame|object|embed)$/.test(el.localName));
    const sure = all.filter((el) => el.contentWindow).map((el) => ({ el, from: el.contentWindow }));
    const embeds = all.filter((el) => el.localName === "embed");
    if (embeds.length === 1) {
      const left = Array.from({ length: window.length }, (_, n) => window[n]).filter((it) => !sure.some(({ from }) => from === it));
      if (left.length === 1) sure.push({ el: embeds[0], from: left[0] });
    }
    return sure.filter(({ el, from }) => !empty(from, el.src ?? el.data));
  };
  const tree = async () => {
    const children = await Promise.all(holders().map(({ el, from }) => new Promise((done) => {
      const ask = ++last;
      const end = (found) => done(found && { ...found, owner: number(el) });
      // The page itself can listen in there, so nothing is sent.
      if (seen(from)) return from.novaTool ? from.novaTool.frames().then(end) : end();
      for (const [old, wait] of waits) if (wait.late && wait.from === from) waits.delete(old);
      const wait = { from, late: false, done: (found) => { waits.delete(ask); end(found); } };
      waits.set(ask, wait);
      from.postMessage({ nova: doc, ask }, "*");
      // One that is loading or busy is left out this time, and is not waited for again before it has said something.
      setTimeout(() => { if (waits.has(ask)) wait.late = true, silent.add(from), end(); }, silent.has(from) ? 20 : 400);
    })));
    return { frame: { id: String(doc), loaderId: String(doc), url: location.href }, childFrames: children.filter(Boolean) };
  };

  // What a screen reader would say.
  const line = (s) => (s ?? "").replace(/\s+/g, " ").trim();
  const TAGS = {
    button: "button", summary: "button", textarea: "textbox", option: "option", nav: "navigation", form: "form",
    table: "table", tr: "row", td: "cell", th: "columnheader", ul: "list", ol: "list", menu: "list", li: "listitem", p: "paragraph",
    dialog: "dialog", main: "main", article: "article", section: "region", aside: "complementary", header: "banner",
    footer: "contentinfo", label: "LabelText", br: "LineBreak", hr: "separator", fieldset: "group", details: "group",
    progress: "progressbar", meter: "meter", iframe: "Iframe", frame: "Iframe", strong: "strong", b: "strong", em: "emphasis",
    i: "emphasis", code: "code", mark: "mark", sup: "superscript", sub: "subscript", time: "time", abbr: "Abbr", pre: "pre",
    blockquote: "blockquote", figure: "figure", dl: "list", dt: "term", dd: "definition", video: "video", audio: "audio",
    canvas: "canvas",
  };
  const INPUTS = {
    checkbox: "checkbox", radio: "radio", range: "slider", number: "spinbutton", search: "searchbox", button: "button",
    submit: "button", reset: "button", image: "button", file: "button", date: "Date", time: "InputTime", month: "Date",
    week: "Date", "datetime-local": "DateTime", color: "ColorWell",
  };
  const role = (el) => {
    const said = (el.getAttribute("role") ?? "").trim().split(/\s+/)[0].toLowerCase();
    if (said && said !== "presentation" && said !== "none") return said === "img" ? "image" : said;
    if (said) return "none";
    const tag = el.localName;
    if (tag === "a" || tag === "area") return el.hasAttribute("href") ? "link" : "generic";
    if (tag === "input") return INPUTS[el.type] ?? "textbox";
    if (tag === "select") return el.multiple || el.size > 1 ? "listbox" : "combobox";
    if (/^h[1-6]$/.test(tag)) return "heading";
    if (tag === "img") return el.getAttribute("alt") === "" ? "none" : "image";
    if (tag === "svg") return el.querySelector(":scope > title") ? "image" : "none";
    return TAGS[tag] ?? "generic";
  };
  const SILENT = /^(script|style|noscript|template|head|title|meta|link|datalist)$/;
  const drawn = (el) => !SILENT.test(el.localName) && el.getAttribute("aria-hidden") !== "true" &&
    (getComputedStyle(el).display !== "none" || el.localName === "option" || el.localName === "optgroup");
  const inside = (node) => node.localName === "slot" && node.assignedNodes().length ? node.assignedNodes() : (node.shadowRoot ?? node).childNodes;
  const isField = (el) => /^(input|select|textarea)$/.test(el.localName);
  // The words of something, without what stands in its fields.
  const words = (node, all = true) => {
    if (node.nodeType === 3) return node.data;
    if (node.nodeType !== 1 || !drawn(node)) return "";
    const said = node.getAttribute("aria-label");
    if (line(said) && all) return ` ${said} `;
    if (node.localName === "img") return ` ${node.alt} `;
    if (isField(node)) return "";
    const own = [...inside(node)].map((n) => words(n)).join("");
    return /^inline/.test(getComputedStyle(node).display) ? own : ` ${own} `;
  };
  const NAMED = /^(button|link|heading|option|tab|menuitem|menuitemcheckbox|menuitemradio|treeitem|switch|checkbox|radio|cell|gridcell|columnheader|rowheader|row|tooltip)$/;
  const name = (el, kind = role(el)) => {
    const by = (el.getAttribute("aria-labelledby") ?? "").split(/\s+/).filter(Boolean)
      .map((id) => el.getRootNode().getElementById?.(id)).filter(Boolean);
    const found = by.length ? by.map((l) => words(l)).join(" ") : el.getAttribute("aria-label");
    if (line(found)) return line(found);
    if (isField(el)) {
      const label = [...(el.labels ?? [])].map((l) => words(l)).join(" ");
      if (line(label)) return line(label);
      if (/^(button|submit|reset)$/.test(el.type) && el.localName === "input") {
        return line(el.value || { submit: "Submit", reset: "Reset" }[el.type]);
      }
      if (el.type === "file") return "Choose File";
      return line(el.alt || el.title || el.placeholder);
    }
    if (el.localName === "img") return line(el.alt || el.title);
    if (el.localName === "svg") return line(el.querySelector(":scope > title")?.textContent);
    if (el.localName === "option") return line(el.label);
    if (el.localName === "optgroup") return line(el.label);
    const own = { fieldset: "legend", table: "caption", figure: "figcaption", details: "summary" }[el.localName];
    const child = own && el.querySelector(`:scope > ${own}`);
    if (child) return line(words(child));
    return line((NAMED.test(kind) && words(el, false)) || el.title || el.placeholder);
  };
  const value = (el, kind) => {
    // Never the words themselves, only that there are some.
    if (nova.isSecret(el)) return el.value ? (el.type === "password" ? "•" : "(hidden)") : "";
    if (el.localName === "select") return [...el.selectedOptions].map((o) => o.label).join(", ");
    if (/^(button|checkbox|radio)$/.test(kind)) return "";
    if (isField(el) || /^(progress|meter)$/.test(el.localName)) return String(el.value ?? "");
    return el.isContentEditable ? el.innerText : el.getAttribute("aria-valuetext") ?? el.getAttribute("aria-valuenow") ?? "";
  };
  const properties = (el, kind) => {
    const all = [], is = (name, value) => all.push({ name, value: { value } });
    const aria = (name) => el.getAttribute(`aria-${name}`);
    if (el.matches(":disabled") || aria("disabled") === "true") is("disabled", true);
    if (/^(checkbox|radio|switch|menuitemcheckbox|menuitemradio)$/.test(kind)) {
      is("checked", el.indeterminate ? "mixed" : "checked" in el ? String(el.checked) : aria("checked") ?? "false");
    }
    if (aria("pressed")) is("pressed", aria("pressed"));
    if (aria("expanded")) is("expanded", aria("expanded") === "true");
    else if (el.localName === "summary") is("expanded", !!el.parentElement?.open);
    if (el.localName === "option" ? el.selected : aria("selected") === "true") is("selected", true);
    if (el.required || aria("required") === "true") is("required", true);
    if (aria("invalid") && aria("invalid") !== "false") is("invalid", true);
    if (nova.focused(el) && document.activeElement !== document.body && !el.contains(document.activeElement?.parentElement ?? null)) is("focused", true);
    if ((el.readOnly && /^(text|search|url|tel|email|password|number|textarea)$/.test(el.type)) || aria("readonly") === "true") is("readonly", true);
    if (el.isContentEditable && !el.parentElement?.isContentEditable) is("editable", "plaintext");
    return all;
  };
  const node = (el) => {
    const kind = role(el);
    const top = el === document.documentElement;
    return {
      nodeId: String(number(el)), backendDOMNodeId: number(el), role: { value: top ? "RootWebArea" : kind },
      name: { value: top ? document.title : name(el, kind) }, value: { value: value(el, kind) },
      ignored: kind === "none" || (kind === "region" && !name(el, kind)), properties: properties(el, kind),
    };
  };
  const reading = () => {
    const all = [];
    const add = (one, parent) => {
      if (one.nodeType === 3) {
        if (!line(one.data) || getComputedStyle(one.parentElement ?? one.getRootNode().host).visibility !== "visible") return null;
        const id = String(number(one));
        all.push({ nodeId: id, parentId: parent, backendDOMNodeId: number(one), role: { value: "StaticText" }, name: { value: line(one.data) } });
        return id;
      }
      if (one.nodeType !== 1 || !drawn(one)) return null;
      const said = { ...node(one), ...(parent ? { parentId: parent } : {}) };
      if (getComputedStyle(one).visibility !== "visible") said.ignored = true;
      all.push(said);
      const leaf = one.localName === "iframe" || one.localName === "frame" || /^(input|textarea|svg)$/.test(one.localName);
      said.childIds = leaf ? [] : [...inside(one)].map((n) => add(n, said.nodeId)).filter(Boolean);
      return said.nodeId;
    };
    add(document.documentElement, null);
    return { nodes: all };
  };

  // Where everything is, as DevTools takes it down: words by their number in one list.
  const layout = () => {
    const strings = [], places = new Map();
    const word = (s) => { if (!places.has(s)) places.set(s, strings.push(s) - 1); return places.get(s); };
    const ids = [], parents = [], attributes = [], clickable = [], at = [], bounds = [], styles = [];
    const kind = word("type"), password = word("password");
    const add = (one, parent, pointed) => {
      const element = one.nodeType === 1;
      if (!(one.nodeType === 3 ? line(one.data) : element && !SILENT.test(one.localName))) return;
      const n = ids.push(number(one)) - 1;
      parents.push(parent);
      attributes.push(one.type === "password" ? [kind, password] : []);
      let rooms, style = [], hand = pointed;
      if (element) {
        const s = getComputedStyle(one);
        rooms = [one.getBoundingClientRect()];
        style = [s.overflowX, s.overflowY, s.position, s.visibility].map(word);
        // Who listens for a press cannot be seen from here. What shows a hand does, and it is the outermost that has it.
        hand = s.cursor === "pointer";
        if (one.hasAttribute("onclick") || one.hasAttribute("onmousedown") || (hand && !pointed) || (one.hasAttribute("tabindex") && one.tabIndex >= 0)) clickable.push(n);
      } else {
        const range = new Range();
        range.selectNodeContents(one);
        rooms = [...range.getClientRects()];
      }
      for (const r of rooms) at.push(n), bounds.push([r.x + scrollX, r.y + scrollY, r.width, r.height]), styles.push(style);
      if (element) for (const child of inside(one)) add(child, n, hand);
    };
    add(document.documentElement, -1, false);
    return {
      strings,
      documents: [{
        frameId: word(String(doc)), scrollOffsetX: scrollX, scrollOffsetY: scrollY,
        nodes: { backendNodeId: ids, parentIndex: parents, attributes, isClickable: { index: clickable } },
        layout: { nodeIndex: at, bounds, styles },
      }],
    };
  };

  // A right press by an agent is felt by the page and opens no menu of the system.
  let quiet = 0;
  addEventListener("contextmenu", (e) => { if (performance.now() < quiet) e.preventDefault(); }, true);

  addEventListener("keyup", () => post({ felt: true }), true);

  const alive = (n) => nodes.get(n)?.deref();
  globalThis.novaTool = {
    doc,
    held: (id) => held.get(id),
    letGo: () => held.clear(),
    quiet: () => { quiet = performance.now() + 2000; },
    // What a call gives back: the value itself, or something to hold it by.
    give: (value, whole) => ({ result: whole ? { value: value ?? null } : { objectId: hold(value) } }),
    tree: async () => ({ frameTree: await tree() }),
    frames: tree,
    told,
    layout,
    reading,
    one: (el) => ({ nodes: el?.isConnected ? [node(el)] : [] }),
    metrics: () => ({
      cssVisualViewport: { clientWidth: innerWidth, clientHeight: innerHeight, pageX: scrollX, pageY: scrollY },
      cssContentSize: { width: document.scrollingElement?.scrollWidth ?? 0, height: document.scrollingElement?.scrollHeight ?? 0 },
    }),
    resolve: (n) => { const found = alive(n); if (!found) throw new Error("It is gone."); return { object: { objectId: hold(found) } }; },
  };
})();
