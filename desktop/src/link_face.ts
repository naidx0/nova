// What a link in a reply names, so it can be drawn by it: a GitHub page by its short name, a file or folder by a mark of
// its format, a file outside the project as unavailable, and a web link whose words name another host with the host it
// really opens. Drawing only: where a click goes stays `openLink`'s (markdown.tsx).
import { fileKind, type FileKind } from "./file_kind";
import { fileUrlOrDrive, linkedFile } from "./file_ref";
import type { ProjectFileList } from "./message_base";

export type Format = "markdown" | "code" | "image" | "pdf" | "table" | "json" | "notebook" | "video" | "audio" | "file" | "folder";
export type Mark = Format | "github";
// `label` stands in for the words only when they are the address itself; `title` is the whole target, for hover and
// focus; `host` is the host the link opens when its words hide it; `missing`: a file the project cannot open.
export type Face = { mark?: Mark; label?: string; title: string; host?: string; missing?: true };

const KINDS: Record<FileKind, Format> = {
  image: "image", svg: "image", pdf: "pdf", video: "video", audio: "audio", csv: "table", tsv: "table", json: "json",
  jsonl: "json", markdown: "markdown", notebook: "notebook",
};
const CODE = new Set(("ts tsx mts cts js jsx mjs cjs rs py go rb java kt kts swift c h cc cpp hpp cs php sh bash zsh fish " +
  "ps1 lua sql html htm css scss sass less vue svelte astro toml yaml yml xml ini gradle dart scala ex exs erl hs ml clj " +
  "r jl zig nim tf proto graphql gql").split(" "));
const nameOf = (path: string) => path.slice(path.replace(/\\/g, "/").lastIndexOf("/") + 1);
export function formatOf(path: string): Format {
  const kind = fileKind(path);
  if (kind) return KINDS[kind];
  const name = nameOf(path), dot = name.lastIndexOf(".");
  return dot > 0 && CODE.has(name.slice(dot + 1).toLowerCase()) ? "code" : "file";
}

export function linkFace(href: string, text: string | undefined, files: ProjectFileList | null): Face | null {
  if (/^https?:\/\//i.test(href)) return webFace(href, text);
  if (!href || /^[#?]/.test(href) || (/^[a-z][a-z\d+.-]*:/i.test(href) && !fileUrlOrDrive.test(href))) return null;
  return fileFace(href, text, files);
}

// The words are the address itself: an autolink, or a link written as its own target.
function written(text: string | undefined, href: string) {
  if (text === undefined) return false;
  const plain = (s: string) => {
    let out = s.trim();
    try {
      out = decodeURI(out);
    } catch {}
    return out.replace(/\/+$/, "");
  };
  return plain(text) === plain(href) || plain(href).replace(/^https?:\/\//i, "") === plain(text);
}

// The host words claim, when they read as an address: with a scheme, `www.`, a path, or a common ending. A file name
// (`README.md`, `app.ts`) claims none.
const ENDINGS = new Set(["com", "org", "net", "io", "dev", "gov", "edu", "co", "info"]);
function claimedHost(text: string): string | null {
  const said = text.trim();
  const found = /^(?:(https?):\/\/)?((?:[\p{L}\p{N}-]+\.)+\p{L}{2,})(?::\d+)?(?=[/?#]|$)/iu.exec(said);
  if (!found) return null;
  const [whole, scheme, host] = found;
  const ending = host.slice(host.lastIndexOf(".") + 1).toLowerCase();
  if (!scheme && !/^www\./i.test(host) && !said.slice(whole.length).startsWith("/") && !ENDINGS.has(ending)) return null;
  try {
    return new URL("http://" + host).hostname;
  } catch {
    return null;
  }
}
const bare = (host: string) => host.replace(/^www\./, "");

function webFace(href: string, text: string | undefined): Face | null {
  let url: URL;
  try {
    url = new URL(href);
  } catch {
    return null;
  }
  const host = url.hostname;
  // A name before `@`, a host in look-alike letters (the browser opens its `xn--` form), or words naming another host:
  // each hides where the link goes, so the host it opens is drawn beside the words.
  const signIn = !!(url.username || url.password);
  const named = text === undefined ? null : claimedHost(text);
  const hidden = signIn || host.split(".").some((part) => part.startsWith("xn--")) || (!!named && bare(named) !== bare(host));
  const github = host === "github.com" || host === "www.github.com";
  const face: Face = { title: href };
  if (github) face.mark = "github";
  const label = github && written(text, href) ? githubLabel(url) : undefined;
  if (label) face.label = label;
  if (hidden) face.host = host;
  return github || hidden ? face : null;
}
// A pull request, an issue, a commit or a repository by the name GitHub gives it; any other page keeps its words.
function githubLabel(url: URL) {
  const [owner, repo, kind, id] = url.pathname.split("/").filter(Boolean);
  if (!owner || !repo) return undefined;
  if (!kind) return owner + "/" + repo;
  if (kind === "pull" && /^\d+$/.test(id)) return "PR #" + id;
  if (kind === "issues" && /^\d+$/.test(id)) return "Issue #" + id;
  if (kind === "commit" && /^[\da-f]{7,40}$/i.test(id)) return id.slice(0, 7);
}

// Every folder a list of files sits in, kept per list.
const folderSets = new WeakMap<readonly string[], Set<string>>();
function folders(list: readonly string[]) {
  let found = folderSets.get(list);
  if (!found) {
    found = new Set();
    for (const file of list) for (let at = file.indexOf("/"); at > 0; at = file.indexOf("/", at + 1)) found.add(file.slice(0, at));
    folderSets.set(list, found);
  }
  return found;
}

function fileFace(href: string, text: string | undefined, files: ProjectFileList | null): Face | null {
  // The path as a person reads it: decoded, a file URL as its path, a line fragment as `:N`.
  const [, raw, hash = ""] = /^([^?#]*)(?:\?[^#]*)?(#.*)?$/.exec(href.trim())!;
  if (!raw) return null;
  let path = raw;
  try {
    path = decodeURIComponent(raw);
  } catch {}
  path = path.replace(/^file:\/\/(?:localhost)?(?=\/)/i, "").replace(/^\/([a-z]:[\\/])/i, "$1");
  const anchor = /^#L(\d+)(?:-L?\d+)?$/.exec(hash)?.[1];
  const [, base, at] = /^(.*?)(?::(\d+)(?::\d+)?)?$/.exec(path)!;
  const line = anchor ?? at;
  const trailing = /[\\/]$/.test(base);
  const hit = files && linkedFile(trailing ? href.replace(/[\\/]+(?=$|[?#])/, "") : href, files.list, files.root);
  const folder = trailing || (!!hit && folders(files!.list).has(hit.path));
  const name = nameOf(base.replace(/[\\/]+$/, ""));
  const shown = anchor ? path + ":" + anchor : path;
  const absolute = /^(?:[a-z]:)?[\\/]/i.test(path);
  const face: Face = {
    mark: folder ? "folder" : formatOf(name),
    title: folder || absolute || !hit ? shown : hit.path + (hit.line ? ":" + hit.line : ""),
  };
  if (written(text, href) && name) face.label = line && !folder ? name + ":" + line : name;
  if (files && !hit) face.missing = true;
  return face;
}
