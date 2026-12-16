import { useEffect, useState } from "react";
import { Check, Copy, FileCode2, glyph } from "./icons";
// Open a page in the system browser (Phosphor ArrowSquareOut).
const ExternalLink = glyph(
  "M224,104a8,8,0,0,1-16,0V59.32l-66.33,66.34a8,8,0,0,1-11.32-11.32L196.68,48H152a8,8,0,0,1,0-16h64a8,8,0,0,1,8,8Zm-40,24a8,8,0,0,0-8,8v72H48V80h72a8,8,0,0,0,0-16H48A16,16,0,0,0,32,80V208a16,16,0,0,0,16,16H176a16,16,0,0,0,16-16V136A8,8,0,0,0,184,128Z",
);
// Fill the screen, and come back (Phosphor ArrowsOut and ArrowsIn, the Brand Book's expand and collapse).
const Expand = glyph(
  "M216,48V96a8,8,0,0,1-16,0V67.31l-50.34,50.35a8,8,0,0,1-11.32-11.32L188.69,56H160a8,8,0,0,1,0-16h48A8,8,0,0,1,216,48ZM106.34,138.34,56,188.69V160a8,8,0,0,0-16,0v48a8,8,0,0,0,8,8H96a8,8,0,0,0,0-16H67.31l50.35-50.34a8,8,0,0,0-11.32-11.32Z",
);
const Collapse = glyph(
  "M213.66,53.66,163.31,104H192a8,8,0,0,1,0,16H144a8,8,0,0,1-8-8V64a8,8,0,0,1,16,0V92.69l50.34-50.35a8,8,0,0,1,11.32,11.32ZM112,136H64a8,8,0,0,0,0,16H92.69L42.34,202.34a8,8,0,0,0,11.32,11.32L104,163.31V192a8,8,0,0,0,16,0V144A8,8,0,0,0,112,136Z",
);
// Take the screen for `el`, or give it back. A browser without the Fullscreen API, one that throws or one that refuses
// leaves things as they are.
export const toggleFullscreen = (full: boolean, el: HTMLElement | null | undefined, doc: Document = document) =>
  Promise.resolve()
    .then(() => (full ? doc.exitFullscreen?.() : el?.requestFullscreen?.()))
    .catch(() => {});
// Whether `text` reached the clipboard; a missing or refused clipboard is a plain false.
export const copyText = (text: string, clipboard: Pick<Clipboard, "writeText"> | undefined = navigator.clipboard) =>
  Promise.resolve()
    .then(() => clipboard!.writeText(text))
    .then(() => true, () => false);
// The actions over an artifact or an inline visual: copy its content, open a page in the system browser, and expand
// it to fill the screen. Expand uses the Fullscreen API: its top layer covers the window even from inside the
// scrolled, virtualized transcript, and Escape comes back.
export function ArtifactActions({ label, copy, target, external, source }: {
  label: string;
  copy: string;
  target: React.RefObject<HTMLElement | null>;
  external?: () => void;
  // A page opened from a changed file: its source, read-only in the diff.
  source?: () => void;
}) {
  const [copied, setCopied] = useState<"" | "Copied" | "Copy failed">("");
  const [full, setFull] = useState(false);
  useEffect(() => {
    const changed = () => setFull(!!target.current && document.fullscreenElement === target.current);
    document.addEventListener("fullscreenchange", changed);
    return () => document.removeEventListener("fullscreenchange", changed);
  }, []);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(""), 1500);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <div className="artActions" role="group" aria-label={label}>
      <button type="button" className="artAct" title={copied || "Copy"} data-failed={copied === "Copy failed" || undefined}
        onClick={() => void copyText(copy).then((ok) => setCopied(ok ? "Copied" : "Copy failed"))}>
        {copied === "Copied" ? <Check /> : <Copy />}
      </button>
      {source && (
        <button type="button" className="artAct" title="View source" onClick={source}>
          <FileCode2 />
        </button>
      )}
      {external && (
        <button type="button" className="artAct" title="Open in browser" onClick={external}>
          <ExternalLink />
        </button>
      )}
      <button type="button" className="artAct" title={full ? "Collapse" : "Expand"} aria-pressed={full}
        onClick={() => void toggleFullscreen(full, target.current)}>
        {full ? <Collapse /> : <Expand />}
      </button>
    </div>
  );
}
