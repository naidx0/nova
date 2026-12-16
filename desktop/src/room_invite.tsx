import { useEffect, useRef, useState } from "react";
import { reason, rpc, useQuery, type DesktopRpc, type Home } from "./api";
import { Manage } from "./session";
import { X } from "./icons";

export default function RoomInvite({ action, initial, channels, thread, close, open }: {
  action: string;
  initial: string;
  channels: Home["channels"];
  thread?: string;
  close: () => void;
  open: (thread: string) => void;
}) {
  const coding = action === "Share";
  const joining = action === "Join room";
  const choosing = action === "Invite person";
  const [channel, choose] = useState(channels.find(c => c.id === "n" + thread)?.id || channels[0]?.id);
  const [revision, refresh] = useState(0);
  const state = useQuery<DesktopRpc["room.state"][1]>("room.state", {}, revision);
  const [link, setLink] = useState<DesktopRpc["room.invite.create"][1]>();
  const [code, setCode] = useState(initial);
  const [offer, preview] = useState<DesktopRpc["room.invite.preview"][1]>();
  const [waiting, wait] = useState(false);
  const [copied, copy] = useState(false);
  const [busy, work] = useState(false);
  const [error, fail] = useState("");
  const fromLink = useRef(initial);
  const room = state.data?.rooms.find(r => r.chat_id === offer?.target.chat_id);
  const shared = state.data?.rooms.find(r => r.thread === (choosing ? channel?.slice(1) : thread));
  useEffect(() => window.nova.listen(({ topic, payload }) => {
    if (topic.startsWith("peer://") || topic.startsWith("peers://")) refresh(n => n + 1);
    if (topic === "peers://invite" && payload?.id === link?.id && payload.state !== "open") setLink(undefined);
    if (topic === "peers://redeemed" && offer && payload?.target?.chat_id === offer.target.chat_id && payload.reply === "refused") {
      wait(false);
      preview(undefined);
      fail("This invitation is no longer available.");
    }
  }), [offer, link]);
  useEffect(() => {
    if (!fromLink.current || state.data?.notice !== null || code !== fromLink.current) return;
    fromLink.current = "";
    void run(submit);
  }, [state.data, code]);
  useEffect(() => {
    if (waiting && room) open(room.thread);
  }, [waiting, room?.thread]);
  const created = useRef(false);
  useEffect(() => {
    if (coding && !initial && !created.current && state.data?.notice === null && !shared) {
      created.current = true;
      void run(submit);
    }
  }, [state.data]);
  async function run(fn: () => Promise<void>) {
    if (busy) return;
    work(true);
    fail("");
    try {
      await fn();
      refresh(n => n + 1);
    } catch (err) {
      fail(reason(err));
    } finally {
      work(false);
    }
  }
  const revoke = (id: string) => run(async () => {
    await rpc("room.invite.revoke", { id });
    if (id === link?.id) setLink(undefined);
  });
  async function submit() {
    if (joining) {
      if (room) return open(room.thread);
      if (offer) {
        await rpc("room.invite.redeem", { code });
        wait(true);
      } else {
        fromLink.current = "";
        preview(await rpc("room.invite.preview", { code, consent: true }));
      }
    } else {
      const made = choosing
        ? await rpc("chat_invite_person", { chat_id: channel, consent: true })
        : await rpc(coding ? "session.share" : "room.invite.create", { thread: thread!, consent: true });
      setLink(made as DesktopRpc["room.invite.create"][1]);
      copy(false);
    }
  }
  const verb = joining ? "Preview" : "Create link";
  const label = state.data?.notice ? "Agree and " + verb.toLowerCase() : verb;
  return (
    <div className="mask" onMouseDown={e => { if (e.target === e.currentTarget) close(); }}>
      <form className="dialog enter" role="dialog" aria-modal="true" aria-label={action}
        onSubmit={e => { e.preventDefault(); void run(submit); }}>
        <div className="line mb-4">
          <h2>{action}</h2>
          <button type="button" title="Close" onClick={close}><X /></button>
        </div>
        {coding && <p>Guests can read past prompts, replies and live output. They start with view access. The agent runs on your computer and account.</p>}
        {coding && shared && <Manage revision={revision} thread={thread!} close={close} />}
        {state.data?.pending.map(p => (
          <section className="mb-4" key={p.request}>
            <b>{p.name} wants to join {p.target.title}</b>
            <small className="block muted break-words">{p.fingerprint}</small>
            <div className="dialogFoot">
              {[false, true].map(yes => (
                <button type="button" className={yes ? "sq solid" : "sq"} key={String(yes)} disabled={busy}
                  onClick={() => run(async () => { await rpc("room.join.answer", { request: p.request, yes }); setLink(undefined); })}>
                  {yes ? "Admit" : "Decline"}
                </button>
              ))}
            </div>
          </section>
        ))}
        {choosing && !channel ? <p>Create a channel to invite someone.</p> : joining ? offer ? (
          <section>
            <b>{offer.target.title}</b>
            <p>Hosted by {offer.maker.name}</p>
            <small className="block muted break-words">{offer.maker.fingerprint}</small>
          </section>
        ) : (
          <label>Invitation link or code
            <input autoFocus required value={code} maxLength={256} disabled={busy}
              placeholder="sequence://join/…" onChange={e => setCode(e.target.value)} />
          </label>
        ) : link ? (
          <>
            <label>Invitation link<input readOnly value={link.link} onFocus={e => e.target.select()} /></label>
            <p>One use. Expires at {new Date(link.expires_at).toLocaleTimeString()}. Keep Nova open to approve the request.</p>
            <div className="dialogFoot">
              <button className="sq" type="button" disabled={busy} onClick={() => revoke(link.id)}>Revoke</button>
              <button className="sq solid" type="button" onClick={() => run(async () => {
                await navigator.clipboard.writeText(link.link);
                copy(true);
              })}>{copied ? "Copied" : "Copy link"}</button>
            </div>
          </>
        ) : (
          <>
            {choosing && <label>Channel<select value={channel} onChange={e => choose(e.target.value)}>
              {channels.map(c => <option key={c.id} value={c.id}>{c.title}</option>)}
            </select></label>}
            <p>{coding ? "Each link works once. You decide who joins." : shared?.role === "member" ? "Only the host can invite people." :
              "Send a single-use link, then approve the person who asks to join. Guests only get this room."}</p>
            {state.data?.invites.filter(i => i.target.chat_id === shared?.chat_id).map(i =>
              <button key={i.id} className="sq" type="button" onClick={() => revoke(i.id)}>Revoke active link</button>)}
          </>
        )}
        {state.data?.notice && <p className="muted mt-4">{state.data.notice}</p>}
        {(error || state.error) && <p role="status" className="red">{error || state.error}</p>}
        {!link && (!choosing || channel) && <div className="dialogFoot">
          {offer && !waiting && <button type="button" className="sq" disabled={busy} onClick={() => preview(undefined)}>Back</button>}
          <button className="sq solid" disabled={!state.data || busy || (joining ? !code.trim() || (waiting && !room) : shared?.role === "member" || (choosing && !channel))}>
            {busy ? "Connecting…" : room ? "Open room" : waiting ? "Waiting for approval" : offer ? "Request to join" :
              label}
          </button>
        </div>}
      </form>
    </div>
  );
}
