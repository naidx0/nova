import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { fileURLToPath } from "node:url";
import { defineConfig, runnerImport, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwind from "@tailwindcss/vite";
import { frameScript, pageCsp } from "./src/genui_csp.ts";
// Render the same empty workspace as the app, with no profile, saved data or engine.
const firstFrame = (): Plugin => ({
  name: "first-frame",
  async transformIndexHtml(html) {
    const { module } = await runnerImport<{ frame: string }>("./first_frame.tsx", {
      root: fileURLToPath(new URL(".", import.meta.url)),
      define: {
        "window.nova": "{}",
        "matchMedia": "() => ({ matches: false })",
        "localStorage.getItem": "() => null",
      },
    });
    return html.replace('<div id="first"></div>', () => '<div id="first">' + module.frame + '</div>');
  },
});
// Keep the React entry under budget as well as the small bootstrap.
const launchBudget = (bytes: number): Plugin => ({
  name: "launch-budget",
  generateBundle(_, bundle) {
    for (const chunk of Object.values(bundle))
      if (chunk.type === "chunk" && (chunk.isEntry || chunk.facadeModuleId?.endsWith("/src/main.tsx")) && Buffer.byteLength(chunk.code) > bytes)
        this.error(`${chunk.fileName} is ${Buffer.byteLength(chunk.code)} bytes, over the ${bytes} byte launch budget`);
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
export default defineConfig({ base: "./", plugins: [react(), tailwind(), genuiCsp(), firstFrame(), launchBudget(380_000)] });
