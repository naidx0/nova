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
// letter among them), an absolute path, a home path or any `..` is no hit.
function parseRef(text: string): FileRef | null {
  const ref = /^(.+?)(?::(\d+)(?::\d+)?|#L(\d+)(?:-L?\d+)?)?$/.exec(text.trim());
  if (!ref || /^[a-z][a-z\d+.-]*:/i.test(ref[1])) return null;
  const path = ref[1].replace(/\\/g, "/").replace(/^(?:\.\/)+/, "");
  if (/^[/~]/.test(path) || path.split("/").some((part) => !part || part === "." || part === "..")) return null;
  // A line named is kept, a 0 as the first line, so the chip still moves an editor open further down.
  const n = ref[2] ?? ref[3];
  return n === undefined ? { path } : { path, line: Math.max(1, Number(n)) };
}
// A bare file name, or the tail of a path, names the one listed file that ends with it; when two do, it names neither.
function listed({ path, line }: FileRef, files: readonly string[]): FileRef | null {
  const at = (hit: string): FileRef => (line === undefined ? { path: hit } : { path: hit, line });
  const { all, byName } = index(files);
  if (all.has(path)) return at(path);
  const name = path.slice(path.lastIndexOf("/") + 1);
  const hits = (byName.get(name) || []).filter((f) => f.endsWith("/" + path));
  return hits.length === 1 ? at(hits[0]) : null;
}
export function resolveFileRef(text: string, files: readonly string[]): FileRef | null {
  const ref = !/\s/.test(text.trim()) && parseRef(text);
  return ref ? listed(ref, files) : null;
}
// Markdown percent-encodes backslashes before the URL filter and link renderer see a Windows path.
export const fileUrlOrDrive = /^(?:file:|[a-z]:(?:[\\/]|%5c))/i;
// A Markdown link's target as a file of the project in `root`: a path from the folder, percent-encoded or not, a
// `file:` URL or an absolute path inside it. A listed file wins as for a chip; any other path inside the folder names
// itself (a file the list leaves out, an ignored one), and the engine keeps every read inside the folder. An absolute
// path elsewhere (a worktree's copy) names the listed file it ends with. A link that leaves the folder names none.
export function linkedFile(href: string, files: readonly string[], root?: string): FileRef | null {
  // A query, and a fragment other than a line (`#L12`), belong to the URL: they come off before the path is read.
  const [, path, , hash = ""] = /^([^?#]*)(\?[^#]*)?(#.*)?$/.exec(href.trim())!;
  if (!path) return null;
  let target: string;
  try {
    target = decodeURIComponent(path + (/^#L\d+(?:-L?\d+)?$/.test(hash) ? hash : "")).replace(/\\/g, "/");
  } catch {
    return null;
  }
  // Reject traversal before looking for a listed worktree suffix.
  if (target.startsWith("//") || target.split("/").includes("..") || /[\x00-\x1f]/.test(target)) return null;
  const url = /^file:\/\/(?:localhost)?(\/.*)$/i.exec(target);
  if (url) target = url[1].replace(/^\/([a-z]:\/)/i, "$1");
  if (/^(?:[a-z]:)?\//i.test(target)) {
    const base = (root || "").replace(/\\/g, "/").replace(/\/+$/, "");
    const fold = (s: string) => (/^[a-z]:/i.test(base) ? s.toLowerCase() : s);
    if (!base || !fold(target).startsWith(fold(base) + "/")) {
      const parts = target.split("/");
      for (let i = 1; i < parts.length; i++) {
        const ref = parseRef(parts.slice(i).join("/"));
        const hit = ref && listed(ref, files);
        if (hit) return hit;
      }
      return null;
    }
    target = target.slice(base.length + 1);
  }
  const ref = parseRef(target);
  return ref ? listed(ref, files) ?? ref : null;
}
