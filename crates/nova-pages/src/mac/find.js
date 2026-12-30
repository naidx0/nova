// Looks for words in a page. The engine of the system finds them too, but says neither how many there are nor which one
// it is at. Lives in Nova's own corner; the marks are of the kind that change nothing in the page.
globalThis.novaFind ??= (() => {
  let all = [], at = -1, sheet = null;
  const names = ["nova-found", "nova-found-here"];
  const clear = () => {
    names.forEach((name) => CSS.highlights?.delete(name));
    all = [], at = -1;
    if (sheet) document.adoptedStyleSheets = document.adoptedStyleSheets.filter((s) => s !== sheet);
    sheet = null;
  };
  const show = () => {
    const here = all[at];
    if (here) {
      const box = here.getBoundingClientRect();
      const seen = box.height && box.top >= 0 && box.bottom <= innerHeight && box.left >= 0 && box.right <= innerWidth;
      if (!seen) here.startContainer.parentElement?.scrollIntoView({ block: "center", inline: "nearest" });
      if (globalThis.Highlight) {
        CSS.highlights.set(names[0], new Highlight(...all));
        const one = new Highlight(here);
        one.priority = 1;
        CSS.highlights.set(names[1], one);
      } else getSelection().setBaseAndExtent(here.startContainer, here.startOffset, here.endContainer, here.endOffset);
    }
    return [at + 1, all.length];
  };
  // The words of the page in one piece, with where each part of it stands. Between two blocks lies the end of a line.
  const read = () => {
    const walk = document.createTreeWalker(document.body ?? document, NodeFilter.SHOW_TEXT);
    const parts = [];
    let text = "", block = null;
    for (let node; (node = walk.nextNode()); ) {
      const around = node.parentElement;
      if (!around || /^(script|style|noscript|textarea|title)$/.test(around.localName) || !around.checkVisibility?.({ visibilityProperty: true })) continue;
      let own = around;
      while (own.parentElement && getComputedStyle(own).display === "inline") own = own.parentElement;
      if (block && own !== block) text += "\n";
      block = own;
      parts.push([text.length, node]);
      text += node.data;
    }
    return [text, parts];
  };
  return {
    look(words) {
      clear();
      words = words.trim();
      if (!words) return [0, 0];
      const [text, parts] = read();
      const plain = words.split(/\s+/).map((w) => w.replace(/[\\^$.*+?()[\]{}|\/-]/g, "\\$&")).join("\\s+");
      let part = 0;
      const place = (n, end) => {
        while (part + 1 < parts.length && parts[part + 1][0] < n + (end ? 0 : 1)) part++;
        return [parts[part][1], Math.min(n - parts[part][0], parts[part][1].length)];
      };
      for (const found of text.matchAll(new RegExp(plain, "giu"))) {
        const range = new Range();
        range.setStart(...place(found.index, false));
        range.setEnd(...place(found.index + found[0].length, true));
        // As many as a person would ever go through.
        if (all.push(range) >= 5000) break;
      }
      if (!all.length) return [0, 0];
      if (globalThis.Highlight) {
        sheet = new CSSStyleSheet();
        sheet.replaceSync(`::highlight(${names[0]}) { background: #ffe58a; color: #000 } ::highlight(${names[1]}) { background: #ff9632; color: #000 }`);
        document.adoptedStyleSheets = [...document.adoptedStyleSheets, sheet];
      }
      // The first one from where the person is.
      at = Math.max(0, all.findIndex((r) => r.getBoundingClientRect().bottom > 0));
      return show();
    },
    next(back) {
      if (all.length) at = (at + (back ? all.length - 1 : 1)) % all.length;
      return show();
    },
  };
})();
