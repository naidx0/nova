// Inline visuals: a Pilot writes a `nova-ui` fence or shows an `inline` card, and both reach the chat as the same small
// HTML and SVG subset (InlineV1). This module reads the card's envelope and is in the launch chunk; the compiler
// (inline_compile.ts) loads with the renderer.
import type { Data } from "./api";

export type InlineV1 = { v: 1; title: string; html: string; height?: number };
export type SceneNode =
  | { op: "text"; text: string }
  | {
      op: "el";
      ns: "html" | "svg";
      tag: string;
      attrs: [string, string][];
      cls: string[];
      when?: [string, number];
      calc?: { tokens: (number | string)[]; digits: number };
      kids: SceneNode[];
    };
export type Scene = { v: 1; root: SceneNode[] };
export type CompileError = "size" | "syntax" | "element" | "attribute" | "layout" | "budget" | "binding";
export type CompileResult = { ok: true; scene: Scene } | { ok: false; code: CompileError; line: number };

export const TITLE_MAX = 120;
export const HTML_MAX = 32 * 1024;
export const WIDGET_MAX = 48 * 1024;
export const HEIGHT_MIN = 80;
export const HEIGHT_MAX = 1200;
export const bytes = (s: string) => new TextEncoder().encode(s).length;
export const clampHeight = (h: number) => Math.min(HEIGHT_MAX, Math.max(HEIGHT_MIN, Math.round(h)));

// The fixed words a reason is shown with; the frame never sends text of its own.
export const reasons: Record<CompileError | "unclosed" | "frame" | "font" | "scene", string> = {
  size: "Too large to show",
  syntax: "Not well-formed markup",
  element: "Uses an element outside the visual subset",
  attribute: "Uses an attribute outside the visual subset",
  layout: "Uses a layout value outside the visual subset",
  budget: "Over the size budget for one visual",
  binding: "Names a control that is not there",
  unclosed: "The visual never finished",
  frame: "Preview unavailable",
  font: "Preview unavailable",
  scene: "Preview unavailable",
};

// A visual's title: an `inline` card names its own; a fence uses its first heading.
export function titleOf(src: string) {
  const h = /<h[34][^>]*>([^<]{1,120})<\/h[34]>/.exec(src)?.[1]?.trim();
  return h && bytes(h) <= TITLE_MAX ? h : "Inline visual";
}

// An `inline` widget row as the store keeps it: `{type: "widget", kind: "inline", data: {v: 1, title, html, height?}}`
// written by the agent. Anything else, or a row too large to read, is not one.
export function inlineWidget(row: Data): InlineV1 | undefined {
  if (row.kind !== "widget" || row.role === "user" || typeof row.body !== "string" || row.body.length > WIDGET_MAX) return;
  let event: Data;
  try {
    event = JSON.parse(row.body);
  } catch {
    return;
  }
  if (event?.type !== "widget" || event.kind !== "inline") return;
  return inlineData(event.data);
}

export function inlineData(data: unknown): InlineV1 | undefined {
  if (!data || typeof data !== "object" || Array.isArray(data)) return;
  const d = data as Data;
  if (Object.keys(d).some((k) => !["v", "title", "html", "height"].includes(k))) return;
  if (d.v !== 1 || typeof d.title !== "string" || typeof d.html !== "string") return;
  const title = d.title.trim();
  if (!title || bytes(title) > TITLE_MAX || !d.html.trim() || bytes(d.html) > HTML_MAX) return;
  if (d.height !== undefined && (!Number.isInteger(d.height) || d.height < HEIGHT_MIN || d.height > 2000)) return;
  const { html, height } = d;
  return height === undefined ? { v: 1, title, html } : { v: 1, title, html, height };
}

