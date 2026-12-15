// The visual subset's compiler: InlineV1 markup to a typed scene, never passed on as markup. The sandboxed frame builds
// the scene with fixed DOM constructors, so a tag, attribute, URL, style or script outside the subset never exists
// there. Anything refused is shown as its source.
import { bytes, HTML_MAX, type CompileError, type CompileResult, type SceneNode } from "./inline_ui";

const DEPTH = 24,
  NODES = 512,
  ATTRS = 16,
  CONTROLS = 16,
  POINTS = 2048,
  TOKENS = 64,
  STACK = 16,
  LIMIT = 10_000;

const html = new Set([
  "section", "div", "p", "h3", "h4", "strong", "em", "small", "code", "span", "ul", "ol", "li", "table", "thead",
  "tbody", "tr", "th", "td", "details", "summary", "label", "br", "hr", "input", "select", "option", "output", "svg",
]);
const svg = new Set(["g", "title", "text", "tspan", "line", "rect", "circle", "ellipse", "polyline", "polygon", "path"]);
const voids = new Set(["br", "hr", "input"]);
// Whitespace between blocks is layout noise; inside running text it is a word gap.
const inline = new Set(["p", "label", "li", "td", "th", "strong", "em", "small", "code", "span", "summary", "h3", "h4", "text", "tspan", "output", "title", "option"]);
export const classes = new Set(["stack", "row", "grid2", "metric", "muted", "num"]);
export const paints = new Set(["none", "currentColor", "chart-1", "chart-2", "chart-3", "chart-4", "chart-5", "chart-6", "t1", "t2", "t3", "line", "bg", "s1", "s2"]);
const geometry = new Set([
  "x", "y", "x1", "y1", "x2", "y2", "cx", "cy", "r", "rx", "ry", "width", "height", "dx", "dy", "stroke-width",
  "font-size", "opacity", "fill-opacity", "stroke-opacity",
]);
const enums: Record<string, Set<string>> = {
  "text-anchor": new Set(["start", "middle", "end"]),
  "dominant-baseline": new Set(["auto", "middle", "central", "hanging", "alphabetic"]),
  "stroke-linecap": new Set(["butt", "round", "square"]),
  "stroke-linejoin": new Set(["miter", "round", "bevel"]),
};
const name = /^[a-z][a-z0-9_]{0,23}$/;
const number = /^[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?$/i;
const finite = (s: string) => (number.test(s.trim()) ? Number(s) : NaN);
const entities: Record<string, string> = { amp: "&", lt: "<", gt: ">", quot: '"', apos: "'", nbsp: "\u00a0" };

class Refused {
  constructor(
    readonly code: CompileError,
    readonly at: number,
  ) {}
}

// Built-in references and numeric ones only; a bare `&` before a space is the word "and".
function decode(raw: string, at: number) {
  return raw.replace(/&(?:#x([0-9a-f]{1,6})|#(\d{1,7})|([a-z]+));|&(?![\s])/gi, (_, hex?: string, dec?: string, named?: string) => {
    if (named !== undefined) {
      if (!(named in entities)) throw new Refused("syntax", at);
      return entities[named];
    }
    if (hex === undefined && dec === undefined) throw new Refused("syntax", at);
    const code = hex !== undefined ? parseInt(hex, 16) : parseInt(dec!, 10);
    if (code === 0 || code > 0x10ffff || (code >= 0xd800 && code <= 0xdfff)) throw new Refused("syntax", at);
    return String.fromCodePoint(code);
  });
}

function numbers(value: string, at: number, max: number) {
  const list = value.trim().split(/[\s,]+/).filter(Boolean).map(finite);
  if (!list.length || list.length > max || list.some((n) => !Number.isFinite(n) || Math.abs(n) > LIMIT))
    throw new Refused("layout", at);
  return list;
}

// Path data: commands and numbers only, so no URL or function can ride in it.
function path(value: string, at: number) {
  if (!/^[\sMmLlHhVvCcSsQqTtAaZz\d.,eE+-]*$/.test(value)) throw new Refused("attribute", at);
  const parts = value.match(/[MmLlHhVvCcSsQqTtAaZz]|[+-]?(?:\d+\.?\d*|\.\d+)(?:e[+-]?\d+)?/gi) ?? [];
  if (!/^\s*[Mm]/.test(value)) throw new Refused("attribute", at);
  for (const p of parts) if (!/^[a-z]$/i.test(p) && Math.abs(Number(p)) > LIMIT) throw new Refused("layout", at);
  return { text: parts.join(" "), count: parts.length };
}

export function postfix(expr: string, controls: Set<string>, at: number) {
  const tokens = expr.trim().split(/\s+/).filter(Boolean);
  if (!tokens.length || tokens.length > TOKENS) throw new Refused("budget", at);
  let depth = 0;
  const out: (number | string)[] = [];
  for (const t of tokens) {
    if (["+", "-", "*", "/", "min", "max"].includes(t)) {
      if (depth < 2) throw new Refused("attribute", at);
      depth--;
      out.push(t);
    } else if (number.test(t)) {
      const n = Number(t);
      if (!Number.isFinite(n)) throw new Refused("attribute", at);
      out.push(n), depth++;
    } else if (name.test(t)) {
      if (!controls.has(t)) throw new Refused("binding", at);
      out.push("$" + t), depth++;
    } else throw new Refused("attribute", at);
    if (depth > STACK) throw new Refused("budget", at);
  }
  if (depth !== 1) throw new Refused("attribute", at);
  return out;
}

type Raw = { tag: string; attrs: Map<string, string>; at: number; kids: (Raw | string)[]; svg: boolean };

// A strict, small tokenizer: explicit end tags (void inputs aside), quoted attributes, no declarations, no
// processing instructions, no CDATA. It never builds DOM, so no parser quirk can turn text into markup.
function parse(src: string): Raw[] {
  const top: Raw = { tag: "",  attrs: new Map(), at: 0, kids: [], svg: false };
  const stack: Raw[] = [top];
  let i = 0,
    nodes = 0;
  while (i < src.length) {
    const lt = src.indexOf("<", i);
    const text = src.slice(i, lt < 0 ? src.length : lt);
    if (text) stack.at(-1)!.kids.push(decode(text, i));
    if (lt < 0) break;
    i = lt;
    if (src.startsWith("<!--", i)) {
      const end = src.indexOf("-->", i + 4);
      if (end < 0) throw new Refused("syntax", i);
      i = end + 3;
      continue;
    }
    if (src[i + 1] === "!" || src[i + 1] === "?") throw new Refused("element", i);
    if (src[i + 1] === "/") {
      const m = /^<\/([a-zA-Z][a-zA-Z0-9-]*)\s*>/.exec(src.slice(i));
      if (!m) throw new Refused("syntax", i);
      const open = stack.at(-1)!;
      if (stack.length < 2 || open.tag !== m[1]) throw new Refused("syntax", i);
      stack.pop();
      i += m[0].length;
      continue;
    }
    const m = /^<([a-zA-Z][a-zA-Z0-9-]*)/.exec(src.slice(i));
    if (!m) throw new Refused("syntax", i);
    const tag = m[1],
      at = i,
      parent = stack.at(-1)!;
    const inSvg = parent.svg || tag === "svg";
    if (inSvg && tag !== "svg" ? !svg.has(tag) : !html.has(tag)) throw new Refused("element", at);
    if (++nodes > NODES) throw new Refused("budget", at);
    i += m[0].length;
    const attrs = new Map<string, string>();
    let closed = false;
    for (;;) {
      const ws = /^\s*/.exec(src.slice(i))![0];
      i += ws.length;
      if (src.startsWith("/>", i)) {
        i += 2;
        closed = true;
        break;
      }
      if (src[i] === ">") {
        i++;
        break;
      }
      if (!ws) throw new Refused("syntax", i);
      const a = /^([a-zA-Z][a-zA-Z0-9_:-]*)(?:\s*=\s*(?:"([^"<]*)"|'([^'<]*)'))?/.exec(src.slice(i));
      if (!a) throw new Refused("syntax", i);
      const key = a[1];
      if (attrs.has(key)) throw new Refused("syntax", i);
      attrs.set(key, a[2] ?? a[3] ?? "");
      if (attrs.size > ATTRS) throw new Refused("budget", i);
      i += a[0].length;
    }
    const node: Raw = { tag, attrs, at, kids: [], svg: inSvg };
    parent.kids.push(node);
    if (!closed && !voids.has(tag)) {
      if (stack.length > DEPTH) throw new Refused("budget", at);
      stack.push(node);
    }
  }
  if (stack.length > 1) throw new Refused("syntax", stack.at(-1)!.at);
  return top.kids.filter((k): k is Raw => typeof k !== "string" || !!k.trim()) as Raw[];
}

function controlsOf(nodes: (Raw | string)[], into: Set<string>, at = 0) {
  for (const n of nodes) {
    if (typeof n === "string") continue;
    if (n.tag === "input" || n.tag === "select") {
      const id = n.attrs.get("name") ?? "";
      if (!name.test(id) || into.has(id)) throw new Refused("binding", n.at);
      into.add(id);
      if (into.size > CONTROLS) throw new Refused("budget", n.at);
    }
    controlsOf(n.kids, into, at);
  }
  return into;
}

function build(nodes: (Raw | string)[], parent: string, controls: Set<string>, budget: { points: number }): SceneNode[] {
  const out: SceneNode[] = [];
  for (const n of nodes) {
    if (typeof n === "string") {
      if (n.trim() || inline.has(parent)) out.push({ op: "text", text: n });
      continue;
    }
    const at = n.at,
      attrs: [string, string][] = [],
      cls: string[] = [];
    const el: Extract<SceneNode, { op: "el" }> = { op: "el", ns: n.svg ? "svg" : "html", tag: n.tag, attrs, cls, kids: [] };
    for (const [key, value] of n.attrs) {
      if (key === "class") {
        for (const c of value.split(/\s+/).filter(Boolean)) {
          if (!classes.has(c)) throw new Refused("attribute", at);
          cls.push(c);
        }
      } else if (key === "data-when") {
        const w = /^([a-z][a-z0-9_]{0,23})=([+-]?\d+(?:\.\d+)?)$/.exec(value.trim());
        if (!w) throw new Refused("attribute", at);
        if (!controls.has(w[1])) throw new Refused("binding", at);
        el.when = [w[1], Number(w[2])];
      } else if (key === "aria-label" || (key === "title" && !n.svg)) {
        attrs.push([key, decode(value, at).slice(0, 200)]);
      } else if (n.svg) svgAttr(n.tag, key, value, at, attrs, cls, budget);
      else htmlAttr(n.tag, key, value, at, attrs, el, controls);
    }
    check(n, attrs, at);
    el.kids = build(n.kids, n.tag, controls, budget);
    out.push(el);
  }
  return out;
}

function svgAttr(tag: string, key: string, value: string, at: number, attrs: [string, string][], cls: string[], budget: { points: number }) {
  if (tag === "svg" && key === "viewBox") {
    const box = numbers(value, at, 4);
    if (box.length !== 4 || box[2] <= 0 || box[3] <= 0) throw new Refused("layout", at);
    attrs.push([key, box.join(" ")]);
  } else if (tag === "svg" && (key === "width" || key === "height" || key === "role" || key === "xmlns")) {
    // The card sizes the drawing itself: a fixed size or a namespace switch is dropped, never applied.
    if (key === "role" && value !== "img") throw new Refused("attribute", at);
  } else if (geometry.has(key)) {
    const [n] = numbers(value, at, 1);
    attrs.push([key, String(n)]);
  } else if (key === "points" && (tag === "polyline" || tag === "polygon")) {
    const list = numbers(value, at, POINTS);
    if (list.length % 2) throw new Refused("layout", at);
    if ((budget.points += list.length / 2) > POINTS) throw new Refused("budget", at);
    attrs.push([key, list.join(" ")]);
  } else if (key === "d" && tag === "path") {
    const d = path(value, at);
    if ((budget.points += d.count) > POINTS) throw new Refused("budget", at);
    attrs.push([key, d.text]);
  } else if (key === "fill" || key === "stroke") {
    if (!paints.has(value)) throw new Refused("attribute", at);
    cls.push(key + "-" + value);
  } else if (key in enums) {
    if (!enums[key].has(value)) throw new Refused("attribute", at);
    attrs.push([key, value]);
  } else if (key === "stroke-dasharray") {
    attrs.push([key, numbers(value, at, 8).join(" ")]);
  } else throw new Refused("attribute", at);
}

function htmlAttr(tag: string, key: string, value: string, at: number, attrs: [string, string][], el: Extract<SceneNode, { op: "el" }>, controls: Set<string>) {
  const int = (lo: number, hi: number) => {
    const n = finite(value);
    if (!Number.isInteger(n) || n < lo || n > hi) throw new Refused("attribute", at);
    return String(n);
  };
  if ((tag === "th" || tag === "td") && (key === "colspan" || key === "rowspan")) attrs.push([key, int(1, 12)]);
  else if (tag === "details" && key === "open") attrs.push([key, ""]);
  else if (tag === "input" && key === "type") {
    if (value !== "range" && value !== "checkbox") throw new Refused("element", at);
    attrs.push([key, value]);
  } else if ((tag === "input" || tag === "select") && key === "name") attrs.push([key, value]);
  else if (tag === "input" && ["min", "max", "step", "value"].includes(key)) {
    const n = finite(value);
    if (!Number.isFinite(n)) throw new Refused("attribute", at);
    attrs.push([key, String(n)]);
  } else if (tag === "input" && key === "checked") attrs.push([key, ""]);
  else if (tag === "option" && key === "value") {
    const n = finite(value);
    if (!Number.isFinite(n)) throw new Refused("attribute", at);
    attrs.push([key, String(n)]);
  } else if (tag === "option" && key === "selected") attrs.push([key, ""]);
  else if (tag === "output" && key === "data-calc") el.calc = { tokens: postfix(decode(value, at), controls, at), digits: el.calc?.digits ?? 0 };
  else if (tag === "output" && key === "data-digits") el.calc = { tokens: el.calc?.tokens ?? [], digits: Number(int(0, 4)) };
  else throw new Refused("attribute", at);
}

// What one element needs whatever order its attributes came in.
function check(n: Raw, attrs: [string, string][], at: number) {
  const get = (k: string) => attrs.find(([key]) => key === k)?.[1];
  if (n.tag === "svg" && (!get("viewBox") || !get("aria-label"))) throw new Refused("attribute", at);
  if (n.tag === "input") {
    const type = get("type");
    if (!type) throw new Refused("element", at);
    if (type === "range") {
      const [min, max, step, value] = ["min", "max", "step", "value"].map((k) => Number(get(k)));
      if (![min, max, step, value].every(Number.isFinite) || step <= 0 || min >= max || value < min || value > max)
        throw new Refused("attribute", at);
    }
  }
  if (n.tag === "output" && n.attrs.has("data-digits") && !n.attrs.has("data-calc")) throw new Refused("attribute", at);
}

const lineOf = (src: string, at: number) => src.slice(0, at).split("\n").length;

export function compile(src: string): CompileResult {
  if (bytes(src) > HTML_MAX) return { ok: false, code: "size", line: 1 };
  try {
    const raw = parse(src);
    const controls = controlsOf(raw, new Set());
    const root = build(raw, "", controls, { points: 0 });
    if (!root.length) return { ok: false, code: "syntax", line: 1 };
    return { ok: true, scene: { v: 1, root } };
  } catch (e) {
    if (e instanceof Refused) return { ok: false, code: e.code, line: lineOf(src, e.at) };
    throw e;
  }
}
