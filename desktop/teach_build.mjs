import { build } from "vite";

// Electron's sandboxed preloads can require Electron, but have no module loader for local files.
await build({
  configFile: false,
  build: {
    lib: { entry: "src/teach_preload.ts", formats: ["cjs"], fileName: () => "teach_preload.cjs" },
    emptyOutDir: false,
    rollupOptions: { external: ["electron"] },
  },
});
