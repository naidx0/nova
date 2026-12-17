import { createRoot } from "react-dom/client";
import "../src/theme.css";

window.nova = {
  listen(listener: Parameters<typeof window.nova.listen>[0]) {
    receive = listener;
    return () => {};
  },
  async call(method: string, params?: { id: string; cols: number; rows: number; data: string }) {
    if (method === "terminal.open") {
      id = params!.id;
      dimensions = params!;
    } else if (method === "terminal.resize") {
      dimensions = params!;
    } else if (method === "terminal.write") {
      writes.push(params!.data);
    }
  },
} as typeof window.nova;

let receive: Parameters<typeof window.nova.listen>[0];
let id: string;
let dimensions: { cols: number; rows: number };
const writes: string[] = [];

export const fixture = {
  get dimensions() { return dimensions; },
  writes,
  output(data: string) {
    receive({ topic: "terminal://data", payload: { id, data } });
  },
};

let Console: typeof import("../src/terminal").default;
const root = createRoot(document.body);
export function theme(value: string) {
  document.documentElement.dataset.theme = value;
  root.render(
    <main className="benchPane" style={{ height: "100vh", padding: 16 }}>
      <button type="button">Outside terminal</button>
      <Console scope={{ project: "fixture" }} theme={value} />
    </main>,
  );
}
void import("../src/terminal").then(async (module) => {
  // Fit the fixture with its final cell width before placing the wrapped match.
  const css = getComputedStyle(document.documentElement);
  await document.fonts.load(css.getPropertyValue("--term-size") + " " + css.getPropertyValue("--mono"));
  Console = module.default;
  theme("light");
});
