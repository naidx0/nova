import { useEffect, useMemo, useRef, useState } from "react";
import { connect, reason, type ConnectInvite, type ConnectStatus } from "./api";
import { X } from "./icons";
import { qrPath } from "./qr";

// Add a device: this computer shows a single-use link as a QR code, and the new one, signed in to the same account,
// proves it holds the link. The person then allows it with one click. The typed code beside a waiting computer stays.

type Started = ConnectInvite & { link: string };
export type View =
  | { step: "starting" }
  | { step: "waiting"; invite: Started }
  | { step: "asking"; invite: Started; key: string; name: string }
  | { step: "done"; name: string }
  | { step: "ended"; why: "expired" | "refused" | "failed" };

/** What a `connect://invite` event makes of the view: only this invite's own events count. */
export function onInvite(view: View, ev: ConnectInvite): View {
  if (view.step !== "waiting" && view.step !== "asking") return view;
  if (ev.expires_at_ms !== view.invite.expires_at_ms) return view;
  if (ev.state === "pending_allow" && ev.key && ev.name)
    return { step: "asking", invite: view.invite, key: ev.key, name: ev.name };
  if (ev.state === "expired") return { step: "ended", why: "expired" };
  return view;
}

/** An invite still on show: closing the window or making a new code cancels it. One that ended needs no cancel. */
export const live = (v: View) => v.step === "waiting" || v.step === "asking";

export function endsIn(expires: number, now: number) {
  const minutes = Math.ceil((expires - now) / 60000);
  return minutes > 1 ? "Ends in " + minutes + " minutes" : minutes === 1 ? "Ends in 1 minute" : "Ended";
}

// Escape closes Add a device wherever focus is, before any menu or drawer under it hears the key. While a call is on
// its way the window stays, and the key still goes no further.
export const escapeKey = (close: () => void, busy: () => boolean) => (e: KeyboardEvent) => {
  if (e.key !== "Escape") return;
  e.preventDefault();
  e.stopImmediatePropagation();
  if (!busy()) close();
};

// The code always sits on a light tile with dark modules, in both themes (pages_v2.css .qrTile), so any camera reads
// it. A link too long for a code (a very long server address) is copied instead.
export function QrTile({ link }: { link: string }) {
  const code = useMemo(() => {
    try {
      return qrPath(link);
    } catch (e) {
      if (e instanceof RangeError) return null;
      throw e;
    }
  }, [link]);
  if (!code) return <p className="muted">This link is too long for a QR code. Copy it to the new device instead.</p>;
  const { size, path } = code;
  return (
    <svg className="qrTile" viewBox={"0 0 " + size + " " + size} style={{ ["--qr-size" as string]: size * 5 + "px" }}
      role="img" aria-label="QR code of the link" shapeRendering="crispEdges">
      <path d={path} fill="currentColor" />
    </svg>
  );
}

// What Allow unlocked, said on the computer that allowed.
export const DONE_NEXT = "Its threads appear in your sidebar. New threads can run there.";

const ENDED = {
  expired: "This code ended. Make a new one to add a device.",
  refused: "Nothing was added, and this code no longer works.",
  failed: "This code no longer works. Make a new one to try again.",
};

export function AddDeviceView({ view, now, busy, error, copied, close, copy, allow, notMine, restart }: {
  view: View;
  now: number;
  busy: boolean;
  error: string;
  copied: boolean;
  close: () => void;
  copy: () => void;
  allow: () => void;
  notMine: () => void;
  restart: () => void;
}) {
  return (
    <div className="mask" onMouseDown={(e) => {
      if (!busy && e.target === e.currentTarget) close();
    }}>
      <div className="dialog addDevice enter" role="dialog" aria-modal="true" aria-label="Add a device" tabIndex={-1}>
        <div className="line mb-4">
          <h2>{view.step === "asking" ? "Allow " + view.name + "?" : "Add a device"}</h2>
          <button type="button" title="Close" aria-label="Close" disabled={busy} onClick={close}><X /></button>
        </div>
        {view.step === "starting" && !error && <p className="muted">Making a code…</p>}
        {view.step === "waiting" && <>
          <p>Open this link on the new computer, signed in to this account.</p>
          <div className="inviteCopy">
            <button type="button" className="sq solid" onClick={copy}>{copied ? "Copied" : "Copy link"}</button>
          </div>
          <div className="inviteMeta">
            <span className="muted">{endsIn(view.invite.expires_at_ms, now)}</span>
            <button type="button" className="typeCode" onClick={close}>Type code instead</button>
          </div>
          {/* A camera on the new computer can read the same link: the other way, folded. */}
          <details className="inviteQr">
            <summary>Show as QR code</summary>
            <QrTile link={view.invite.link} />
          </details>
        </>}
        {view.step === "asking" && <>
          <p>{view.name} opened your link and is waiting. Allow it only if it is your device.</p>
          <div className="dialogFoot">
            <button type="button" className="sq" disabled={busy} onClick={notMine}>Not mine</button>
            <button type="button" className="sq solid" disabled={busy} onClick={allow}>{busy ? "Allowing…" : "Allow"}</button>
          </div>
        </>}
        {view.step === "done" && <>
          <p>{view.name} is in your account now.</p>
          <p className="muted">{DONE_NEXT}</p>
          <div className="dialogFoot">
            <button type="button" className="sq solid" autoFocus onClick={close}>Done</button>
          </div>
        </>}
        {view.step === "ended" && <>
          <p>{ENDED[view.why]}</p>
          <div className="dialogFoot">
            <button type="button" className="sq solid" onClick={restart}>New code</button>
          </div>
        </>}
        {error && <p role="status" className="red">{error}</p>}
      </div>
    </div>
  );
}

export default function AddDevice({ close, changed }: {
  close: () => void;
  changed: (s: ConnectStatus) => void;
}) {
  const [view, setView] = useState<View>({ step: "starting" });
  const [now, setNow] = useState(Date.now);
  const [busy, setBusy] = useState(false);
  const [error, fail] = useState("");
  const [copied, setCopied] = useState(false);
  const [round, restart] = useState(0);
  // What the window shows and whether a call is on its way, as its listeners and cleanups last saw them.
  const shown = useRef(view);
  shown.current = view;
  const held = useRef(busy);
  held.current = busy;
  const shut = useRef(close);
  shut.current = close;
  useEffect(() => {
    const key = escapeKey(() => shut.current(), () => held.current);
    window.addEventListener("keydown", key, true);
    return () => window.removeEventListener("keydown", key, true);
  }, []);
  useEffect(() => {
    let gone = false;
    setView({ step: "starting" });
    fail("");
    setCopied(false);
    connect.invite_start().then(
      (invite) => {
        if (gone) return void connect.invite_cancel().catch(() => {});
        setNow(Date.now());
        setView({ step: "waiting", invite });
      },
      (e) => { if (!gone) fail(reason(e)); },
    );
    const off = window.nova.listen(({ topic, payload }) => {
      if (topic === "connect://invite") setView((v) => onInvite(v, payload as ConnectInvite));
    });
    return () => {
      gone = true;
      off();
      if (live(shown.current)) void connect.invite_cancel().catch(() => {});
    };
  }, [round]);
  useEffect(() => {
    if (view.step !== "waiting") return;
    const left = view.invite.expires_at_ms - now;
    if (left <= 0) return setView({ step: "ended", why: "expired" });
    const tick = setTimeout(() => setNow(Date.now()), left % 60000 || 60000);
    return () => clearTimeout(tick);
  }, [view, now]);
  const end = (why: "refused" | "failed") => setView({ step: "ended", why });
  return <AddDeviceView view={view} now={now} busy={busy} error={error} copied={copied} close={close}
    copy={() => {
      if (view.step !== "waiting") return;
      navigator.clipboard.writeText(view.invite.link).then(() => setCopied(true), (e) => fail(reason(e)));
    }}
    allow={async () => {
      if (view.step !== "asking" || busy) return;
      setBusy(true);
      fail("");
      try {
        const status = await connect.invite_allow(view.key);
        setView({ step: "done", name: view.name });
        changed(status);
      } catch (e) {
        fail(reason(e));
        end("failed");
      } finally {
        setBusy(false);
      }
    }}
    notMine={() => {
      end("refused");
      void connect.invite_cancel().catch(() => {});
    }}
    restart={() => restart((n) => n + 1)} />;
}

/** The held invite JoinDevice sends now: each one once while it is held, and nothing kept once it is let go, so the
 *  same link opened again later is sent again. */
export function toSend(sent: { current?: string }, invite?: string) {
  if (!invite) return void (sent.current = undefined);
  if (sent.current === invite) return;
  return (sent.current = invite);
}

// On a computer that waits to be admitted: the link from Add a device on another computer of the account. An `invite`
// a connect link carried is sent at once, never shown, and `took` lets it go: it is sent once, whatever comes back.
export function JoinDevice({ invite, took }: { invite?: string; took?: () => void }) {
  const [link, setLink] = useState("");
  const [busy, setBusy] = useState(false);
  const [note, setNote] = useState("");
  const [error, fail] = useState("");
  const sent = useRef<string>(undefined);
  async function send(value: string) {
    setBusy(true);
    fail("");
    setNote("");
    try {
      await connect.invite_join(value);
      setLink("");
      setNote("Sent. Allow this computer on your other one.");
    } catch (err) {
      fail(reason(err));
    } finally {
      setBusy(false);
    }
  }
  useEffect(() => {
    const value = toSend(sent, invite);
    if (!value) return;
    took?.();
    void send(value);
  }, [invite]);
  return (
    <form className="connectAdmit" onSubmit={(e) => {
      e.preventDefault();
      if (busy || !link.trim()) return;
      void send(link.trim());
    }}>
      <input name="link" required autoComplete="off" spellCheck={false} maxLength={300} value={link}
        onChange={(e) => setLink(e.target.value)} placeholder="Link from Add a device"
        aria-label="Link from Add a device on your other computer" />
      <button className="primary" disabled={busy || !link.trim()}>{busy ? "Sending…" : "Join"}</button>
      {note && <small role="status">{note}</small>}
      {error && <small className="red" role="alert">{error}</small>}
    </form>
  );
}
