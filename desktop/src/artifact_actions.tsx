import { useEffect, useState } from "react";
import { Check, Copy, glyph } from "./icons";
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
// The actions over an artifact or an inline visual: copy its content, open a page in the system browser, and expand
// it to fill the screen. Expand uses the Fullscreen API: its top layer covers the window even from inside the
// scrolled, virtualized transcript, and Escape comes back.
export function ArtifactActions({ label, copy, target, external }: {
  label: string;
  copy: string;
  target: React.RefObject<HTMLElement | null>;
  external?: () => void;
}) {
  const [copied, setCopied] = useState(false);
  const [full, setFull] = useState(false);
  useEffect(() => {
    const changed = () => setFull(!!target.current && document.fullscreenElement === target.current);
    document.addEventListener("fullscreenchange", changed);
    return () => document.removeEventListener("fullscreenchange", changed);
  }, []);
  useEffect(() => {
    if (!copied) return;
    const timer = setTimeout(() => setCopied(false), 1500);
    return () => clearTimeout(timer);
  }, [copied]);
  return (
    <div className="artActions" role="group" aria-label={label}>
      <button type="button" className="artAct" title={copied ? "Copied" : "Copy"}
        onClick={() => void navigator.clipboard.writeText(copy).then(() => setCopied(true))}>
        {copied ? <Check /> : <Copy />}
      </button>
      {external && (
        <button type="button" className="artAct" title="Open in browser" onClick={external}>
          <ExternalLink />
        </button>
      )}
      <button type="button" className="artAct" title={full ? "Collapse" : "Expand"} aria-pressed={full}
        onClick={() => void (full ? document.exitFullscreen() : target.current?.requestFullscreen())?.catch(() => {})}>
        {full ? <Collapse /> : <Expand />}
      </button>
    </div>
  );
}
