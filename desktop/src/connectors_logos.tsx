import marks from "../../docs/design/v2/src/brand_logos18.json";
import drive from "../../assets/icons/logo-drive.svg";
import supermemory from "../../assets/icons/logo-supermemory.svg";
import search from "../../assets/icons/logo-web-search.svg";
import { Plug } from "./icons";

const masks: Record<string, string> = {
  drive,
  supermemory,
  "web-search": search,
};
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
