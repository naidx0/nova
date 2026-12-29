// What a page of this computer writes into its console. This stands in the page's own world, so nowhere else.
(() => {
  const name = location.hostname;
  if (location.protocol !== "file:" && !/^(localhost|.+\.localhost|127\.\d+\.\d+\.\d+|\[::1\])$/.test(name)) return;
  const small = (it) => typeof it === "string" ? it.slice(0, 500) : it instanceof Error ? `${it.name}: ${it.message}`
    : it && typeof it === "object"
      ? `${it.constructor?.name ?? "Object"} { ${Object.keys(it).slice(0, 10).map((k) => `${k}: ${it[k] && typeof it[k] === "object" ? "…" : String(it[k]).slice(0, 80)}`).join(", ")} }`
      : String(it);
  let left = 20;
  for (const kind of ["error", "warn", "log", "info"]) {
    console[kind] = new Proxy(console[kind], { apply(was, who, all) {
      if (left === 20) setTimeout(() => left = 20, 1000);
      if (left-- > 0) {
        try {
          dispatchEvent(new CustomEvent("nova-console", { detail: `${kind}: ${all.slice(0, 8).map(small).join(" ")}`.slice(0, 500) }));
        } catch {}
      }
      return Reflect.apply(was, who, all);
    } });
  }
})();
