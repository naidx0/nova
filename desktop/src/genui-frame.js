// The one script an inline visual's frame runs, allowed by its hash. It builds a compiled scene with fixed DOM
// constructors, keeps the visual's controls local, and talks to the host over the one port it was handed.
(function () {
  "use strict";
  var HTML = ["section", "div", "p", "h3", "h4", "strong", "em", "small", "code", "span", "ul", "ol", "li", "table",
    "thead", "tbody", "tr", "th", "td", "details", "summary", "label", "br", "hr", "input", "select", "option", "output", "svg"];
  var SVG = ["g", "title", "text", "tspan", "line", "rect", "circle", "ellipse", "polyline", "polygon", "path"];
  var ATTRS = ["aria-label", "title", "colspan", "rowspan", "open", "type", "name", "min", "max", "step", "value",
    "checked", "selected", "viewBox", "x", "y", "x1", "y1", "x2", "y2", "cx", "cy", "r", "rx", "ry", "width", "height",
    "dx", "dy", "stroke-width", "font-size", "opacity", "fill-opacity", "stroke-opacity", "points", "d", "text-anchor",
    "dominant-baseline", "stroke-linecap", "stroke-linejoin", "stroke-dasharray"];
  var CLS = /^(?:stack|row|grid2|metric|muted|num|(?:fill|stroke)-(?:none|currentColor|chart-[1-6]|t[123]|line|bg|s[12]))$/;
  var NAME = /^[a-z][a-z0-9_]{0,23}$/;
  var TOKEN = /^--[a-z0-9-]{1,24}$/;
  var NS = "http://www.w3.org/2000/svg";
  var root = document.getElementById("root");
  var port = null, values = Object.create(null), outputs = [], groups = [], seq = 0, last = -1, raf = 0;

  function has(list, x) { return list.indexOf(x) >= 0; }
  function num(x) { return typeof x === "number" && isFinite(x); }

  function theme(t) {
    if (!t || typeof t !== "object" || (t.mode !== "light" && t.mode !== "dark") || !t.vars || typeof t.vars !== "object") return false;
    var el = document.documentElement;
    el.setAttribute("data-theme", t.mode);
    el.style.colorScheme = t.mode;
    Object.keys(t.vars).forEach(function (k) {
      var v = t.vars[k];
      if (TOKEN.test(k) && typeof v === "string" && v.length <= 200 && !/[;{}<>\\]|url\(/i.test(v)) el.style.setProperty(k, v);
    });
    return true;
  }

  function build(nodes, parent, depth) {
    if (!Array.isArray(nodes) || depth > 32) throw new Error("scene");
    nodes.forEach(function (n) {
      if (n && n.op === "text" && typeof n.text === "string") return parent.appendChild(document.createTextNode(n.text));
      if (!n || n.op !== "el" || !Array.isArray(n.attrs) || !Array.isArray(n.cls)) throw new Error("scene");
      var svg = n.ns === "svg";
      if (svg ? !(n.tag === "svg" || has(SVG, n.tag)) : !has(HTML, n.tag) || n.tag === "svg") throw new Error("scene");
      var el = svg ? document.createElementNS(NS, n.tag) : document.createElement(n.tag);
      n.attrs.forEach(function (a) {
        if (!Array.isArray(a) || !has(ATTRS, a[0]) || typeof a[1] !== "string") throw new Error("scene");
        el.setAttribute(a[0], a[1]);
      });
      n.cls.forEach(function (c) {
        if (!CLS.test(c)) throw new Error("scene");
        el.classList.add(c);
      });
      if (n.when) {
        if (!NAME.test(n.when[0]) || !num(n.when[1])) throw new Error("scene");
        groups.push({ el: el, name: n.when[0], is: n.when[1] });
      }
      if (n.calc) {
        if (n.tag !== "output" || !Array.isArray(n.calc.tokens) || !num(n.calc.digits)) throw new Error("scene");
        outputs.push({ el: el, tokens: n.calc.tokens, digits: Math.max(0, Math.min(4, n.calc.digits)) });
      }
      if (n.tag === "input" || n.tag === "select") control(el, n);
      build(n.kids, el, depth + 1);
      parent.appendChild(el);
    });
  }

  function control(el, n) {
    var name = "";
    n.attrs.forEach(function (a) { if (a[0] === "name") name = a[1]; });
    if (!NAME.test(name)) throw new Error("scene");
    var read = function () {
      values[name] = el.type === "checkbox" ? (el.checked ? 1 : 0) : Number(el.value);
      update();
    };
    el.addEventListener(n.tag === "select" || el.type === "checkbox" ? "change" : "input", read);
    // A select reads its options once they are built.
    queueMicrotask(function () {
      values[name] = el.type === "checkbox" ? (el.checked ? 1 : 0) : Number(el.value);
      update();
    });
  }

  // Postfix arithmetic over the controls' numbers: no names but theirs, no functions, no code.
  function calc(tokens) {
    var stack = [];
    for (var i = 0; i < tokens.length; i++) {
      var t = tokens[i];
      if (typeof t === "number") stack.push(t);
      else if (typeof t === "string" && t[0] === "$") stack.push(Number(values[t.slice(1)]));
      else {
        var b = stack.pop(), a = stack.pop();
        if (t === "+") stack.push(a + b);
        else if (t === "-") stack.push(a - b);
        else if (t === "*") stack.push(a * b);
        else if (t === "/") stack.push(b === 0 ? NaN : a / b);
        else if (t === "min") stack.push(Math.min(a, b));
        else if (t === "max") stack.push(Math.max(a, b));
        else return NaN;
      }
    }
    return stack.length === 1 ? stack[0] : NaN;
  }

  function update() {
    outputs.forEach(function (o) {
      var v = calc(o.tokens);
      o.el.textContent = isFinite(v) && Math.abs(v) < 1e15 ? v.toFixed(o.digits) : "\u2014";
    });
    groups.forEach(function (g) { g.el.toggleAttribute("hidden", values[g.name] !== g.is); });
    schedule();
  }

  // Read the root's own box only: the document keeps an old, taller height when the content shrinks.
  function schedule() {
    if (raf || !port) return;
    raf = requestAnimationFrame(function () {
      raf = 0;
      var box = root.getBoundingClientRect();
      if (!box.width || !isFinite(box.height)) return;
      var h = Math.max(80, Math.min(1200, Math.ceil(box.height)));
      if (h === last) return;
      last = h;
      port.postMessage({ v: 1, op: "size", seq: ++seq, h: h });
    });
  }

  function fonts(list) {
    if (!Array.isArray(list) || !document.fonts) return Promise.resolve();
    return Promise.all(list.map(function (f) {
      if (!f || (f.family !== "Geist" && f.family !== "Geist Mono") || !(f.data instanceof ArrayBuffer)) return null;
      return new FontFace(f.family, f.data, { weight: "100 900" }).load().then(function (face) { document.fonts.add(face); });
    }));
  }

  function fail(reason) {
    if (port) port.postMessage({ v: 1, op: "failed", reason: reason });
  }

  function first(e) {
    var d = e.data;
    if (e.source !== parent || port || !d || d.v !== 1 || d.op !== "mount" || !e.ports || e.ports.length !== 1) return;
    removeEventListener("message", first);
    port = e.ports[0];
    port.onmessage = function (m) {
      var x = m.data;
      if (x && x.v === 1 && x.op === "theme" && theme(x.theme)) schedule();
    };
    addEventListener("pagehide", function () { port.close(); });
    if (!theme(d.theme)) return fail("scene");
    fonts(d.fonts).catch(function () { return null; }).then(function () {
      try {
        if (!d.scene || d.scene.v !== 1) throw new Error("scene");
        build(d.scene.root, root, 0);
      } catch (_) {
        return fail("scene");
      }
      root.hidden = false;
      new ResizeObserver(schedule).observe(root, { box: "border-box" });
      update();
    });
  }
  addEventListener("message", first);
})();
