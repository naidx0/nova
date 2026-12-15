import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwind from "@tailwindcss/vite";
import { frameScript, pageCsp } from "./src/genui_csp.ts";
// The launch chunk is read before the first paint; pages, Markdown, the editor and the terminal load after it.
const launchBudget = (bytes: number): Plugin => ({
  name: "launch-budget",
  generateBundle(_, bundle) {
    for (const chunk of Object.values(bundle))
      if (chunk.type === "chunk" && chunk.isEntry && chunk.code.length > bytes)
        this.error(`${chunk.fileName} is ${chunk.code.length} bytes, over the ${bytes} byte launch budget`);
  },
});
// An inline visual's frame inherits the page's policy, so the page allows exactly its one reviewed script, by the hash
// of the same bytes genui.tsx puts in the frame. No other script is allowed.
export const frameHash = () =>
  createHash("sha256")
    .update(frameScript(readFileSync(new URL("./src/genui-frame.js", import.meta.url), "utf8")), "utf8")
    .digest("base64");
const genuiCsp = (): Plugin => ({
  name: "genui-csp",
  transformIndexHtml(html) {
    const next = html.replace(/content="(default-src[^"]*)"/, (_, csp: string) => `content="${pageCsp(csp, frameHash())}"`);
    if (next === html) throw new Error("index.html has no Content-Security-Policy to extend");
    return next;
  },
});
export default defineConfig({ base: "./", plugins: [react(), tailwind(), genuiCsp(), launchBudget(380_000)] });
