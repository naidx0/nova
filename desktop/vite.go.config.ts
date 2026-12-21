// The phone page (go/): the app's own components over the encrypted link to a computer. Built apart from the desktop
// window, into target/phone-page. `node scripts/remote-web.mjs` makes go/dist first.
import { fileURLToPath } from "node:url";
import { defineConfig, type Plugin } from "vite";
import react from "@vitejs/plugin-react";
import tailwind from "@tailwindcss/vite";
import { pageCsp } from "./src/genui_csp.ts";
import { frameHash } from "./vite.config.ts";
// The relays' host names end in a dot ("use1-1.relay.n0.iroh.link."), which no policy can name, so go/index.html allows
// connections by scheme. Scripts stay limited to the page's own.
const csp = (): Plugin => ({
  name: "go-csp",
  transformIndexHtml: (html, { server }) => html.replace(/content="(default-src[^"]*)"/, (_, own: string) => {
    // The link is WebAssembly, which a page's policy has to allow by name.
    const wasm = pageCsp(own, frameHash()).replace("script-src 'self'", "script-src 'self' 'wasm-unsafe-eval'");
    return `content="${server ? wasm.replace("script-src", "script-src 'unsafe-inline'").replace("connect-src", "connect-src ws:") : wasm}"`;
  }),
});
export default defineConfig({
  root: fileURLToPath(new URL("./go", import.meta.url)),
  base: "./",
  build: { outDir: "../../target/phone-page", emptyOutDir: true, target: "es2022" },
  plugins: [react(), tailwind(), csp()],
});
