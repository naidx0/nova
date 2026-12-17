// What a file opens as, by its name: a picture, a drawing, a PDF, a film, a sound, a table, JSON, a notebook and
// Markdown each have a view of their own (file_preview.tsx, loaded the first time one opens); anything else is text
// in the editor. The engine checks the bytes against the name (envapi::thread::shown_as) before any of them is drawn.
export type FileKind = "image" | "svg" | "pdf" | "video" | "audio" | "csv" | "tsv" | "json" | "jsonl" | "markdown" | "notebook";
// Each extension's kind and the one type the engine may answer for it: a picture, a PDF, a film or a sound by its
// bytes, everything else as text.
const TYPES: Record<string, [FileKind, string]> = {
  png: ["image", "image/png"],
  jpg: ["image", "image/jpeg"],
  jpeg: ["image", "image/jpeg"],
  gif: ["image", "image/gif"],
  webp: ["image", "image/webp"],
  avif: ["image", "image/avif"],
  bmp: ["image", "image/bmp"],
  ico: ["image", "image/x-icon"],
  pdf: ["pdf", "application/pdf"],
  mp4: ["video", "video/mp4"],
  m4v: ["video", "video/mp4"],
  mov: ["video", "video/quicktime"],
  webm: ["video", "video/webm"],
  mp3: ["audio", "audio/mpeg"],
  wav: ["audio", "audio/wav"],
  ogg: ["audio", "audio/ogg"],
  m4a: ["audio", "audio/mp4"],
  svg: ["svg", "text/plain"],
  csv: ["csv", "text/plain"],
  tsv: ["tsv", "text/plain"],
  json: ["json", "text/plain"],
  jsonl: ["jsonl", "text/plain"],
  ndjson: ["jsonl", "text/plain"],
  md: ["markdown", "text/plain"],
  markdown: ["markdown", "text/plain"],
  ipynb: ["notebook", "text/plain"],
};
const extension = (path: string) => {
  const name = path.slice(path.replace(/\\/g, "/").lastIndexOf("/") + 1);
  const dot = name.lastIndexOf(".");
  return dot > 0 ? name.slice(dot + 1).toLowerCase() : "";
};
export const fileKind = (path: string): FileKind | null => TYPES[extension(path)]?.[0] ?? null;
// The type the engine must have answered for `path`: anything else is not drawn.
export const fileType = (path: string): string | undefined => TYPES[extension(path)]?.[1];
// Kinds read as bytes and drawn as they are; the rest are text, with their source a toggle away.
export const binaryKind = (kind: FileKind) => kind === "image" || kind === "pdf" || kind === "video" || kind === "audio";
