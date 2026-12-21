// The open thread's transcript and the questions over its composer. Both draw what the bridge sends after the
// first paint, so they are not in the launch chunk: main.tsx starts loading this module as the window opens.
import { preventRepeat, useAnswer } from "./answer";
import { OutputCard } from "./output_menu";
import { Fragment, Suspense, lazy, memo, useCallback, useEffect, useLayoutEffect, useMemo, useRef, useState } from "react";
import { useVirtualizer } from "@tanstack/react-virtual";
import { call, readHtmlPage, type Change, type Data, type Panel, type TurnArtifact } from "./api";
import type { Position } from "./queries";
import type { Phase } from "./message_base";
import { Avatar, ChevronDown, ChevronRight, Shimmer } from "./icons";
import {
  ArtifactChip,
  artifactsByTurn,
  chipLabel,
  liveVerb,
  loadMarkdown,
  Message,
  parsedBody,
  PilotLive,
  type PreviewRef,
  type TurnVisual,
  pilotVerb,
  runningCommand,
  Steps,
  Visual,
  VisualBoundary,
  WaitingOn,
  waitingOn,
  workLog,
  Working,
} from "./message";
import { ms } from "./motion";
import { Bot } from "./roster";
import SwitchLines, { SWITCHES } from "./switches";
const Switches = memo(SwitchLines);
const InlineFile = lazy(() => import("./workbench").then((m) => m.filePreview()).then((m) => ({ default: m.InlineFile })));
const Changed = lazy(() => import("./workbench").then((m) => ({ default: m.Changed })));
function Preview({ data, thread, open }: { data: PreviewRef; thread: string; open: TranscriptProps["open"] }) {
  const name = data.title || ("path" in data ? data.path : "document");
  return (
    <VisualBoundary fallback={<p className="genuiReason" role="status">Couldn’t preview {name}.</p>}>
      <Suspense fallback={<small>Opening preview...</small>}>
        <InlineFile data={data} thread={thread} open={open} />
      </Suspense>
    </VisualBoundary>
  );
}

// A failed handoff that was sent again reads once, as the new send: its divider, the message copy after it and that
// turn's rows are not drawn (docs/CORE-API.md, "Send again"; Store::resent_messages finds the same copy).
export function dropResent(rows: Data[]) {
  const run = (r: Data) => parsedBody(r)?.run;
  const gone = new Set<number>();
  rows.forEach((again, a) => {
    if (again.kind !== "context_handoff_again") return;
    const h = rows.findLastIndex((r, i) => i < a && r.kind === "context_handoff" && run(r) === run(again));
    const c = rows.findIndex((r, i) => i > h && i < a && r.role === "user");
    if (h < 0 || c < 0) return;
    gone.add(rows[h].id);
    for (let i = c; i < a && (i === c || rows[i].role !== "user"); i++) gone.add(rows[i].id);
  });
  return gone.size ? rows.filter((r) => !gone.has(r.id)) : rows;
}
// A tool call to approve, or an agent's questions: those pop up over the composer one at a time, each answer a tile,
// and go back together.
export function Approval({
  question,
  refresh,
}: {
  question: Data;
  refresh: () => void;
}) {
  const { item: q, fields, vendor } = question;
  const [at, go] = useState(0);
  const count: number = fields?.length ?? 0;
  const last = count <= 1 || at === count - 1;
  // The next question opens only once this one is answered; the browser says what is missing.
  const next = (form: HTMLFormElement) => {
    const set = form.querySelectorAll("fieldset")[at];
    const missing = [...(set?.elements ?? [])].find((el) => !(el as HTMLInputElement).checkValidity());
    if (missing) (missing as HTMLInputElement).reportValidity();
    else go(at + 1);
  };
  const { answer, busy, error } = useAnswer(String(q.thread_id), q.id, refresh);
  return (
    <form
      className={fields ? "approval ask enter" : "approval"}
      onKeyDown={preventRepeat}
      onSubmit={(e) => {
        e.preventDefault();
        if (busy || !last || (vendor && !fields)) return;
        if (!vendor) return void answer({ decision: "allow" });
        const f = new FormData(e.currentTarget);
        answer({
          decision: "reply",
          answers: Object.fromEntries(
            fields.map((v: Data) => [
              v.id,
              v.type === "picks" ? f.getAll(v.id) : f.get(v.id),
            ]),
          ),
        });
      }}
    >
      {fields ? (
        <div className="askHead">
          <b>{vendor && q.tool !== "elicitation" ? "Question" : q.label}</b>
          {count > 1 && <span className="askStep num">{at + 1 + " of " + count}</span>}
        </div>
      ) : (
        <b>{/exitplanmode/i.test(q.tool) ? "Leave plan mode" : q.label}</b>
      )}
      {!vendor && question.once && <p>{question.once}</p>}
      {fields ? (
        fields.map((v: Data, i: number) => (
          <fieldset key={v.id} hidden={i !== at} disabled={busy}>
            <legend>{v.label}</legend>
            {v.options ? (
              v.options.map((o: string) => (
                <label key={o} className="askOption">
                  <input
                    required={v.type === "pick"}
                    type={v.type === "pick" ? "radio" : "checkbox"}
                    name={v.id}
                    value={o}
                  />
                  <span>{o}</span>
                </label>
              ))
            ) : (
              <input required name={v.id} />
            )}
          </fieldset>
        ))
      ) : question.device ? null : !vendor ? (
        <pre>{JSON.stringify(q.input, null, 2)}</pre>
      ) : (
        <p>Private answers cannot be entered here.</p>
      )}
      {error && <p role="alert">{error}</p>}
      <div className="flex justify-end gap-2">
        <button type="button" disabled={busy} onClick={() => answer({ decision: "deny" })}>
          Decline
        </button>
        {!vendor && question.once === null && (
          <button type="button" disabled={busy} onClick={() => answer({ decision: "always" })}>Always allow</button>
        )}
        {at > 0 && <button type="button" disabled={busy} onClick={() => go(at - 1)}>Back</button>}
        {last ? (
          <button disabled={busy || (vendor && !fields)} className="primary">
            {vendor ? "Send answers" : "Approve"}
          </button>
        ) : (
          <button key="next" type="button" disabled={busy} className="primary" onClick={(e) => next(e.currentTarget.form!)}>Next</button>
        )}
      </div>
    </form>
  );
}
type TranscriptProps = {
  root?: string;
  slotWaiting?: boolean;
  // The thread shown: its pasted pictures and changed pages are read from where it runs.
  thread?: string;
  // The thread's subagents, and how to stop the running ones: a turn waiting on them says so in its run.
  agents?: Data[];
  stopAgents?: () => void;
  stopAgent?: (id: string) => void;
  // Stops the running turn: a command it still runs goes with it.
  stopTurn?: () => void;
  messages: Data[];
  position?: Position;
  live: string;
  breaks?: number[];
  phases?: Phase[];
  working: boolean;
  finished?: boolean;
  // When a message to this DM or channel was sent, while its run is still in flight.
  sent?: number;
  turns?: { id: number; files: Change[] }[];
  conversation?: { pilot?: Data; members: Data[]; pilots: Data[]; speaker?: string };
  artifacts: TurnArtifact[];
  open: (p: Panel) => void;
};
function byline(conversation: TranscriptProps["conversation"], id?: string) {
  if (!conversation) return {};
  const member = conversation.members.find((m) => m.id === id);
  const pilot = conversation.pilot || conversation.pilots.find(
    (p) => p.id === member?.pilot?.id || p.id === id,
  );
  const author = pilot?.name || member?.name || id;
  return {
    author,
    face: member?.kind === "person" ? <Avatar /> : author && <Bot id={pilot?.id || id || author} />,
  };
}

type TurnProps = Pick<TranscriptProps, "conversation" | "open" | "root" | "thread" | "agents" | "stopAgent" | "stopAgents" | "stopTurn"> & {
  turn: Data[];
  shown: Data[];
  opened: number;
  chips: ReturnType<typeof artifactsByTurn>;
  edits: Map<number, Change[]>;
  active?: boolean;
  live?: boolean;
  parts?: ReturnType<typeof workLog>;
};

const TurnSection = memo(function TurnSection({
  turn, shown, opened, chips, edits, conversation, open, root, thread, parts, active, live,
  agents = [], stopAgents, stopAgent, stopTurn,
}: TurnProps) {
  const channel = !!conversation;
  const { log, reply, replyKeys, replyRows, visuals, flow, writing, compacting } = useMemo(() => parts ?? workLog(turn, "", { channel }), [parts, turn, channel]);
  const [expanded, expand] = useState<boolean>();
  const [preview, select] = useState<{ id: number; path?: string; stored?: boolean; request?: number }>();
  const visual = ({ key, data }: TurnVisual) => "html" in data
    ? <Visual key={key} data={data} />
    : thread && <Preview key={key} data={data} thread={thread} open={open} />;
  const switches = turn.some((m) => SWITCHES.includes(m.kind));
  const arrived = (row?: Data) => !!conversation && !!row && row.created_at >= opened - SENT_SLACK_MS;
  const first = turn[0],
    last = turn.at(-1)!;
  const launchers = chips.get(first.id)?.flatMap((a, _, group) => {
    if (thread && visuals.some(({ data }) => ("artifact_id" in data && data.artifact_id === a.id) ||
      ("path" in data && data.path === a.path))) return [];
    const label = chipLabel(a, group);
    const page = a.language === "html" || a.kind === "html" || /\.html?$/i.test(a.path);
    const saved = { artifact_id: a.id, title: label, language: page ? "html" : a.language || a.kind };
    const data = a.path && !page ? { path: a.path, title: label, artifact_id: a.id } : saved;
    return [{ artifact: a, label, data, saved, page }];
  });
  const selected = launchers?.find(({ artifact }) => artifact.id === preview?.id);
  const waiting = active && !conversation ? waitingOn(turn, agents) : [];
  // A steer ends the lead's turn, but its side threads can outlive it.
  const independent = !conversation && !waiting.length ? agents.filter(a => a.running) : [];
  const command = active && !conversation && !waiting.length ? runningCommand(turn) : undefined;
  const details = (id: string) => open({ tool: "Side thread", name: id });
  const authors = conversation ? replyRows : [];
  const bylines = reply.map((_, i) => byline(conversation, authors[i]?.author || conversation?.speaker));
  const seconds = Math.max(0, Math.round((last.created_at - first.created_at) / 1000));
  const steps = (from: number, to: number, current: boolean) => (
    <Steps key={(active ? "live" : "steps") + from} rows={log.slice(from, to)} seconds={seconds}
      root={root} active={active} writing={!current} hideThinking={channel}
      shared={{ first: from === 0, all: log, open: expanded, set: expand }}
      waiting={current && (waiting.length || command) ? (
        <WaitingOn agents={waiting} command={command} details={details}
          stop={command ? stopTurn : stopAgents} stopThread={stopAgent} />
      ) : undefined} />
  );
  const lastWork = flow.findLastIndex(part => typeof part === "object" && "from" in part);
  // The same keyed list holds streaming and stored words, even as a later command arrives.
  const content = flow.map((part, index) => {
    if (typeof part !== "number" && "boundary" in part) return (
      <div className="compacted num" key={"compact" + part.boundary}>
        Compacted context
        {part.before != null && part.after != null && part.before > part.after &&
          <span>{part.before.toLocaleString("en-US")} → {part.after.toLocaleString("en-US")}</span>}
      </div>
    );
    if (typeof part !== "number") return "from" in part
      ? steps(part.from, part.to, !compacting && index === lastWork && (!writing || !!waiting.length || !!command))
      : visual(part);
    const i = part;
    return (
      <Message
        key={replyKeys[i]}
        {...(i && bylines[i].author === bylines[i - 1].author ? {} : bylines[i])}
        user={false}
        inline={!conversation}
        text={reply[i]}
        streaming={active && writing && !!live && i === reply.length - 1}
        rise={arrived(authors[i]) || (!!conversation && !authors[i] && active)}
      />
    );
  });
  if (active && !compacting && !writing && lastWork < 0 && !channel) content.push(steps(0, 0, true));
  // Files and switches sit between the work and the final answer.
  if (edits.has(first.id) || switches) content.splice(lastWork + 1, 0,
    <Fragment key="changes">
      {edits.has(first.id) && (
        <Suspense fallback={null}>
          <Changed changes={edits.get(first.id)!} thread={thread}
            open={(p) => open({ ...p, turn: { id: first.id, thread, folder: root } })} />
        </Suspense>
      )}
      {switches && <Switches turn={turn} all={shown} />}
    </Fragment>,
  );
  return (
    <>
      {first.role === "user" && (
        <Message user text={first.body} author={first.author} thread={thread} rise={arrived(first)} />
      )}
      {content}
      {!!launchers?.length && (
        <div className="artifactChipRow">
          {launchers.map(({ artifact: a, label, page }) => {
            const expanded = preview?.id === a.id;
            const show = (path?: string) => void loadMarkdown().then((m) => path && thread
              ? m.openArtifact(a, readHtmlPage(thread, path), open)
              : m.openArtifact(a, call("artifact", { id: a.id, thread: a.thread }), open));
            return (
              <OutputCard className="artifactChipGroup" key={a.id} name={label}
                file={thread ? { thread, artifact_id: a.id } : undefined} openPage={page ? show : undefined}
                preview={(path) => select((prev) => ({ id: a.id, path, stored: !path, request: (prev?.request ?? 0) + 1 }))}>
                {(trigger) => <>
                  <ArtifactChip artifact={a} label={label} onOpen={() => show()} />
                  {thread && (
                    <button className="artAct" title={expanded ? "Hide preview" : "Preview in chat"}
                      aria-label={(expanded ? "Hide preview of " : "Preview in chat: ") + label}
                      aria-expanded={expanded} onClick={() => select(expanded ? undefined : { id: a.id })}>
                      {expanded ? <ChevronDown /> : <ChevronRight />}
                    </button>
                  )}
                  {trigger}
                </>}
              </OutputCard>
            );
          })}
        </div>
      )}
      {thread && selected && <Preview key={`${preview?.id}:${preview?.request ?? 0}`} thread={thread} open={open}
        data={preview?.path && selected.page ? { ...selected.saved, pagePath: preview.path }
          : preview?.stored ? selected.saved : selected.data} />}
      {switches && <Switches turn={turn} all={shown} late />}
      {!!independent.length && (
        <WaitingOn agents={independent} independent details={details} stop={stopAgents} stopThread={stopAgent} />
      )}
    </>
  );
});

const estimatedTurnHeight = 240;

export const Transcript = memo(function Transcript({
  messages,
  position,
  live,
  breaks,
  phases,
  finished,
  working,
  sent,
  turns,
  conversation: room,
  artifacts,
  open,
  root,
  slotWaiting,
  agents = [],
  stopAgents,
  stopAgent,
  stopTurn,
  thread,
}: TranscriptProps) {
  // A queued turn still has Stop, but none of its steps are running yet.
  const waitingForSlot = working && slotWaiting && !room;
  working = working && !waitingForSlot;
  const el = useRef<HTMLDivElement>(null);
  const restore = useRef(position?.id);
  const follow = useRef(restore.current == null);
  const pinned = useRef<number | undefined>(undefined);
  const still = useRef(0);
  const spacer = useRef<HTMLDivElement>(null);
  const [nearHistory, showHistory] = useState(true);
  // The virtualizer only knows the history's height. When the newest reply fills the pane it
  // would still mount several entire Markdown turns above the viewport.
  const checkHistory = useCallback((pane: HTMLElement) => {
    if (spacer.current) showHistory(pane.scrollTop < spacer.current.offsetHeight + estimatedTurnHeight);
  }, []);
  const keep = useCallback(() => {
    const pane = el.current;
    if (!pane) return;
    const selection = window.getSelection();
    const selecting = selection && !selection.isCollapsed && selection.getRangeAt(0).intersectsNode(pane);
    if (follow.current && !selecting) {
      pane.scrollTop = pane.scrollHeight;
      pinned.current = pane.scrollTop;
    }
    checkHistory(pane);
  }, [checkHistory]);
  // The column keeps to its end from its first paint and whenever it or its pane changes size (a streamed word, the
  // live block coming or folding, a picture loading, the composer growing), in the frame it changes, so the bubble
  // being written never drops out of view and jumps back. Scrolled up, it stays where the person put it.
  useLayoutEffect(() => {
    const pane = el.current;
    const column = pane?.firstElementChild;
    if (!pane || !column) return;
    const sizes = new ResizeObserver(keep);
    sizes.observe(pane);
    sizes.observe(column);
    return () => sizes.disconnect();
  }, [keep]);
  // A bubble rises in when it arrives while the conversation is open; what was there when it opened stays still.
  const [opened] = useState(Date.now);
  const conversation = useMemo(() => room, [room?.pilot, room?.members, room?.pilots, room?.speaker]);
  const leaving = useLeaving(working && !!conversation?.pilot);
  const chips = useMemo(() => artifactsByTurn(artifacts), [artifacts.length ? artifacts : null]);
  const edits = useMemo(() => new Map(turns?.map((t) => [t.id, t.files])), [turns?.length ? turns : null]);
  const shown = useMemo(() => dropResent(messages), [messages]);
  const groups = useMemo(() => {
    const list: Data[][] = [];
    for (const msg of shown) {
      if (!list.length || msg.role === "user") list.push([]);
      list.at(-1)!.push(msg);
    }
    return list;
  }, [shown]);
  const shared = useMemo(() => ({ shown, opened, chips, edits, conversation, open, root, thread }),
    [shown, opened, chips, edits, conversation, open, root, thread]);
  // Only history is windowed. The newest section stays in normal flow under the spacer.
  // A handful of long Markdown replies can cost more to remount than dozens of short turns.
  // Count history only, so the newest reply never switches layouts as it streams.
  const windowed = useMemo(() => groups.length > 30 || groups.slice(0, -1)
    .reduce((size, turn) => size + turn.reduce((n, m) => n + m.body.length, 0), 0) > 16_384, [groups]);
  const count = Math.max(0, groups.length - 1);
  const rows = useVirtualizer({
    enabled: windowed,
    count,
    getScrollElement: () => el.current,
    getItemKey: useCallback((i: number) => groups[i][0].id, [groups]),
    estimateSize: () => estimatedTurnHeight,
    initialOffset: () => {
      const at = groups.findIndex((g) => g[0].id === restore.current);
      return at >= 0 ? at * estimatedTurnHeight : follow.current ? count * estimatedTurnHeight : el.current?.scrollTop ?? 0;
    },
    overscan: 2,
  });
  const height = rows.getTotalSize();
  // Only our send interrupts restoration. Rooms track it by time. In shared coding
  // threads the store stamps guest prompts with an author and leaves ours unset.
  const first = groups.at(-1)?.[0];
  const prompt = room ? sent : first?.role === "user" && first.author == null ? first.id : undefined;
  const previous = useRef(prompt);
  useLayoutEffect(() => {
    if (prompt != null && prompt !== previous.current) {
      restore.current = undefined;
      follow.current = true;
    }
    previous.current = prompt;
    // A question swaps the working line for changed files. Chromium can clamp the offset
    // between layouts even if the final boxes have the same size and no resize fires.
    keep();
  }, [height, prompt, working, keep]);
  const visible = nearHistory ? rows.getVirtualItems() : [];
  // Save the first visible turn on departure. Its absolute scroll position can change when the
  // virtualizer replaces estimates with measurements, so restore relative to its message id.
  useLayoutEffect(() => {
    const pane = el.current;
    if (!pane || !position) return;
    return () => {
      position.id = undefined;
      if (follow.current) return;
      const top = pane.getBoundingClientRect().top;
      for (const section of pane.querySelectorAll<HTMLElement>(".measure > section[data-turn]")) {
        const rect = section.getBoundingClientRect();
        if (rect.bottom <= top) continue;
        position.id = Number(section.dataset.turn);
        position.offset = top - rect.top;
        break;
      }
    };
  }, [position]);
  useLayoutEffect(() => {
    const pane = el.current;
    if (!pane || restore.current == null) return;
    const row = pane.querySelector<HTMLElement>(`[data-turn="${restore.current}"]`);
    if (!row) return;
    const align = () => {
      pane.scrollTop += row.getBoundingClientRect().top - pane.getBoundingClientRect().top + (position?.offset ?? 0);
    };
    align();
    const frame = requestAnimationFrame(() => {
      align();
      restore.current = undefined;
    });
    return () => cancelAnimationFrame(frame);
  });
  const history = useMemo(() => {
    const draw = (turn: Data[]) => <TurnSection turn={turn} {...shared} />;
    return windowed ? visible.map((row) => (
      <section key={row.key} ref={rows.measureElement} data-turn={row.key} data-index={row.index} className="longRow"
        style={{ "--at": row.start + "px" } as React.CSSProperties}>
        {draw(groups[row.index])}
      </section>
    )) : groups.slice(0, -1).map((turn) => <section key={turn[0].id} data-turn={turn[0].id}>{draw(turn)}</section>);
  }, [groups, shared, windowed, visible, rows]);
  const last = groups.at(-1);
  const channel = !!conversation;
  const parts = useMemo(() => last && workLog(last, live, { active: working, channel, breaks, phases }),
    [last, live, working, channel, breaks, phases]);
  // Before the first read the stream alone is the turn: its replies stand or fold by their phase as they will once read.
  const early = useMemo(() => !last && live ? workLog([], live, { active: working, channel, breaks, phases }) : undefined,
    [last, live, working, channel, breaks, phases]);
  // While the turn is still on its steps, the live block carries the clock; once it is writing, the line below does.
  const writing = channel ? !!parts?.reply.length : !!parts?.writing;
  // A Pilot's turn in flight: the last turn once the store has its message, nothing of it before then.
  const ours = sent === undefined || (last?.[0]?.role === "user" && last[0].created_at >= sent - SENT_SLACK_MS);
  const now = ours ? last ?? [] : [];
  const verb = pilotVerb(now, !!live);
  // This turn's reply has begun (streamed or stored): its byline carries the Pilot's mark, so the live line does not.
  const replied = ours && writing;
  return (
    <div
      className="scroll transcript"
      ref={el}
      onScroll={(e) => {
        const t = e.currentTarget;
        // Our scroll can arrive after the bottom moves but before ResizeObserver catches up.
        if (t.scrollTop !== pinned.current) follow.current = t.scrollHeight - t.scrollTop - t.clientHeight < 64;
        pinned.current = undefined;
        checkHistory(t);
        // The thumb shows only while the column moves.
        t.dataset.scrolling = "";
        clearTimeout(still.current);
        still.current = window.setTimeout(() => delete t.dataset.scrolling, 900);
      }}
    >
      <div className={windowed ? "measure longList" : "measure"}>
        {windowed && <div ref={spacer} style={{ height }} />}
        {last && history.concat(
          <section key={last[0].id} data-turn={last[0].id}>
            <TurnSection turn={last} {...shared} parts={parts} active={working} live={!!live && !finished}
              agents={agents} stopAgents={stopAgents} stopAgent={stopAgent} stopTurn={stopTurn} />
          </section>
        )}
        {early?.reply.map((text, i, shown) => (
          <Message key={early.replyKeys[i]} {...(i ? {} : byline(conversation, conversation?.speaker))} text={text}
            user={false} inline={!conversation} streaming={working && !finished && i === shown.length - 1}
            rise={!!conversation} />
        ))}
        {parts?.compacting ? (
          <div role="status" className="working"><Shimmer text="Compacting context" /></div>
        ) : (working || leaving) && conversation?.pilot ? (
          <PilotLive
            turn={now}
            writing={!!live || (leaving && replied)}
            since={now[0]?.created_at ?? sent}
            leaving={leaving}
            stop={stopTurn}
            face={replied || live ? undefined : <Bot id={conversation.pilot.id} state={verb === "Thinking…" ? "thinking" : "working"} />}
          />
        ) : waitingForSlot ? (
          <Working since={last?.[0]?.created_at} verb="Waiting for a free agent slot" />
        ) : working && (writing || conversation || !groups.length) && (
          <Working since={groups.at(-1)?.[0]?.created_at}
            verb={conversation ? "Working" : writing ? "Writing" : liveVerb(groups.at(-1) ?? [])} />
        )}
      </div>
    </div>
  );
});
// A stored message's time and the moment it was sent are read from two clocks of one computer.
const SENT_SLACK_MS = 2000;
// The live block of a Pilot's DM stays a moment after its turn ends, folding away (theme.css .pilotLive[data-leaving]),
// so the reply above it settles instead of dropping by the block's height. Under reduced motion it goes at once.
function useLeaving(on: boolean) {
  const [held, hold] = useState(on);
  useEffect(() => {
    if (on) return void hold(true);
    if (!held) return;
    const fold = matchMedia("(prefers-reduced-motion: reduce)").matches
      ? 0
      : ms(getComputedStyle(document.documentElement).getPropertyValue("--t-fold"));
    const timer = window.setTimeout(() => hold(false), fold);
    return () => clearTimeout(timer);
  }, [on, held]);
  return held && !on;
}
