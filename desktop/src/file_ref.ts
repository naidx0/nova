// An inline code span in a message, as the project file it names. Only a path the project lists is a hit, so a file
// a reply merely mentions (one it has not made yet, or another project's) stays plain code.
export type FileRef = { path: string; line?: number };
type Index = { all: Set<string>; byName: Map<string, string[]> };
const indexes = new WeakMap<readonly string[], Index>();
function index(files: readonly string[]): Index {
  let found = indexes.get(files);
  if (found) return found;
  found = { all: new Set(files), byName: new Map() };
  for (const path of files) {
    const name = path.slice(path.lastIndexOf("/") + 1);
    const same = found.byName.get(name);
    if (same) same.push(path);
    else found.byName.set(name, [path]);
  }
  indexes.set(files, found);
  return found;
}
// `path`, `./path`, `path:12`, `path:12:4` or `path#L12`. The path stays inside the project: a URI (any scheme, a drive
// letter among them), an absolute path, a home path or any `..` is no hit. A bare file name, or the tail of a path,
// names the one listed file that ends with it; when two do, it names neither.
export function resolveFileRef(text: string, files: readonly string[]): FileRef | null {
  const ref = /^(.+?)(?::(\d+)(?::\d+)?|#L(\d+)(?:-L?\d+)?)?$/.exec(text.trim());
  if (!ref || /\s/.test(ref[1]) || /^[a-z][a-z\d+.-]*:/i.test(ref[1])) return null;
  const path = ref[1].replace(/\\/g, "/").replace(/^(?:\.\/)+/, "");
  if (/^[/~]/.test(path) || path.split("/").some((part) => !part || part === "." || part === "..")) return null;
  // A line named is kept, a 0 as the first line, so the chip still moves an editor open further down.
  const n = ref[2] ?? ref[3];
  const at = (hit: string): FileRef => (n === undefined ? { path: hit } : { path: hit, line: Math.max(1, Number(n)) });
  const { all, byName } = index(files);
  if (all.has(path)) return at(path);
  const name = path.slice(path.lastIndexOf("/") + 1);
  const hits = (byName.get(name) || []).filter((f) => f.endsWith("/" + path));
  return hits.length === 1 ? at(hits[0]) : null;
}
