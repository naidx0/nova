import marks from "../../docs/design/v2/src/brand_logos18.json";
import drive from "../../assets/icons/logo-drive.svg";
import supermemory from "../../assets/icons/logo-supermemory.svg";
import search from "../../assets/icons/logo-web-search.svg";
import claude from "../../assets/icons/logo-claude.svg";
import codex from "../../assets/icons/logo-codex.svg";
import gemini from "../../assets/icons/logo-gemini.svg";
import grok from "../../assets/icons/logo-grok.svg";
import cursor from "../../assets/icons/logo-cursor.svg";
import opencode from "../../assets/icons/logo-opencode.svg";
import antigravity from "../../assets/icons/logo-antigravity.svg";
import devin from "../../assets/icons/logo-devin.svg";
import kiro from "../../assets/icons/logo-kiro.svg";
import fx from "../../assets/icons/logo-fx.svg";
import pi from "../../assets/icons/logo-pi.svg";
import { Plug } from "./icons";

const masks: Record<string, string> = {
  drive,
  supermemory,
  "web-search": search,
};
// Each agent CLI's own mark, one colour: the mask is filled with the text colour, so it sits in light and dark alike.
const providerMarks: Record<string, string> = {
  claude, codex, gemini, grok, cursor, opencode, antigravity, devin, kiro, fx, pi,
};
export function ProviderLogo({ id, className = "size-4" }: { id: string; className?: string }) {
  if (!Object.hasOwn(providerMarks, id)) return <Plug data-logo={id} className={className} />;
  return (
    <span
      aria-hidden
      data-logo={id}
      className={"shrink-0 bg-current " + className}
      style={{ mask: 'url("' + providerMarks[id] + '") center / contain no-repeat' }}
    />
  );
}
export function ServiceLogo({ name }: { name: string }) {
  const id = name.trim().toLowerCase().split(/[ /]/)[0];
  const mark = Object.hasOwn(marks, id)
    ? marks[id as keyof typeof marks]
    : undefined;
  const mask = Object.hasOwn(masks, id) ? masks[id] : undefined;
  return (
    <span
      aria-hidden
      data-logo={id}
      className="grid size-10 shrink-0 place-items-center rounded-(--r-card) bg-[var(--s1)] text-(color:--t1)"
    >
      {mark && typeof mark !== "string" ? (
        <svg viewBox="0 0 24 24" className="size-5!" fill="currentColor">
          <path d={mark.d} />
        </svg>
      ) : mask ? (
        <span
          className="size-5 bg-current"
          style={{ mask: 'url("' + mask + '") center / contain no-repeat' }}
        />
      ) : (
        <Plug />
      )}
    </span>
  );
}
