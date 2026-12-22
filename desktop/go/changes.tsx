// What a thread changed, read on a phone: the files, then one file's hunks. The computer sends the hunks alone.
import { useState } from "react";
import { useQuery, type Change, type DesktopRpc } from "../src/api";
import { ArrowLeft, ChevronRight, Dots } from "../src/icons";

export type Line = { kind: "hunk" | "add" | "del" | "same" | "note"; at?: number; text: string };
/** A patch's lines, each with its number in the file it is read from: the new one, or the old one when taken out. */
export function lines(patch: string): Line[] {
  let was = 0;
  let is = 0;
  return patch.replace(/\n$/, "").split("\n").map((row): Line => {
    const hunk = /^@@ -(\d+)(?:,\d+)? \+(\d+)(?:,\d+)? @@ ?(.*)$/.exec(row);
    if (hunk) {
      [was, is] = [Number(hunk[1]), Number(hunk[2])];
      return { kind: "hunk", text: hunk[3] };
    }
    const text = row.slice(1);
    if (row[0] === "+") return { kind: "add", at: is++, text };
    if (row[0] === "-") return { kind: "del", at: was++, text };
    if (row[0] === "\\") return { kind: "note", text: text.trim() };
    was++;
    return { kind: "same", at: is++, text };
  });
}
export const sum = (files: Change[]) => files.reduce((s, f) => [s[0] + (f.add ?? 0), s[1] + (f.del ?? 0)], [0, 0]);
export const Count = ({ add, del }: { add: number | null; del: number | null }) => (
  <span className="goCount">{!!add && <i className="green">+{add}</i>}{!!del && <i className="red">{"\u2212" + del}</i>}</span>
);

export function Changes({ thread, start }: { thread: string; start?: string }) {
  const files = useQuery<Change[]>("changes", { thread });
  const [name, open] = useState(start);
  const patch = useQuery<DesktopRpc["patch"][1]>(name ? "patch" : "", { thread, name });
  if (name) return (
    <div className="diff">
      <button className="wide" onClick={() => open(undefined)}><ArrowLeft />
        <span className="path truncate">{name}</span>{patch.data && <Count {...patch.data} />}</button>
      {!patch.data && !patch.error && <div className="hush"><Dots /> Reading the change</div>}
      {patch.error && <p role="alert">{patch.error}</p>}
      {patch.data && <div className="hunks"><div>
        {!patch.data.text && <p className="note">This file has no text to compare.</p>}
        {patch.data.text && lines(patch.data.text).map((l, i) => (
          <div key={i} data-kind={l.kind}><i>{l.at}</i><code>{l.text}</code></div>
        ))}
      </div></div>}
      {patch.data?.cut && <p className="note">The rest of this change is on the computer.</p>}
    </div>
  );
  return (
    <>
      {!files.data && !files.error && <div className="hush"><Dots /> Reading changes</div>}
      {files.error && <p role="alert">{files.error}</p>}
      {files.data && !files.data.length && <p className="note">Nothing is changed in its folder now.</p>}
      {files.data?.map((f) => (
        <button className="wide" key={f.name} onClick={() => open(f.name)}>
          <span className="path truncate grow">{f.name}</span><Count add={f.add} del={f.del} /><ChevronRight />
        </button>
      ))}
    </>
  );
}
