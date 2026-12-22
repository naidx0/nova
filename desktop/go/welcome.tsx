// The page with no computer yet: scan the code Nova shows, or paste its link.
import "../src/pages_v2.css";
import "../src/theme.css";
import "./go.css";
import { useState } from "react";
import { createRoot } from "react-dom/client";
import { connectionMessage } from "./link";
import { Orb } from "./orb";
import { pairing, type Session } from "./boot";

/** Open the page on a code, as scanning it does. */
export async function openCode(text: string) {
  const { computer, secret } = await pairing(text);
  if (!secret) throw new Error();
  history.replaceState({ pasted: computer.host }, "", "#" + text.trim().split("#").at(-1)!);
  location.reload();
}

export function PasteCode() {
  const [text, type] = useState("");
  const [bad, say] = useState("");
  return (
    <form className="paste" onSubmit={(e) => {
      e.preventDefault();
      openCode(text).catch(() => say("That is not a link from Nova. Copy it again from the computer."));
    }}>
      <input onPaste={event => { if (!event.clipboardData.getData("text")) say(connectionMessage({kind:"paste"})); }} value={text} onChange={(e) => { type(e.target.value); say(""); }} placeholder="Paste the link from Nova"
        aria-label="Link from Nova" autoComplete="off" autoCapitalize="off" spellCheck={false} />
      <button className="sq solid" disabled={!text.trim()}>Connect</button>
      {bad && <p role="alert">{bad}</p>}
    </form>
  );
}

function Welcome({ bad }: { bad?: string }) {
  return (
    <main className="hello">
      <Orb />
      <h1>Your threads, in your hand</h1>
      <p>On your computer, open Nova, then Settings, Phone and computers, and press Add a device. Point this device's camera at the code.</p>
      {bad && <p role="alert">{bad}</p>}
      <PasteCode />
      <small>Your computer runs everything. The connection is encrypted from end to end, and there is no account to make.</small>
    </main>
  );
}
export const mount = (session: Session) => createRoot(document.getElementById("root")!).render(<Welcome bad={session.bad} />);
