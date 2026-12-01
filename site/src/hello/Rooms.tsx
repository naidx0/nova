import { useEffect, useLayoutEffect, useRef, useState, type ReactNode } from 'react';
import { Icon } from '@/brand/Icon';
import { pilot, type PilotKey } from '@/brand/pilots';
import { useReducedMotion } from '@/brand/motion';
import { Eyes, Face, Mention, Person, WorkingLine } from '@/app/kit';
import { TEAMMATES } from './Things';
import { job, mode, planName, readDecision, type Setup } from './script';

/**
 * The rooms the visitor can walk into once the company is set up: a chat with each hire, the channels,
 * a message from a person, and the coding thread, which can be run again: steps, a change, one
 * approval and a receipt. Each plays in real time. Nothing here runs anything.
 */
export type View = { kind: 'nova' } | { kind: 'pilot'; who: PilotKey } | { kind: 'channel'; name: 'general' | 'launch' } | { kind: 'person'; name: string } | { kind: 'thread' };
/** A room other than the talk with Nova. */
export type RoomView = Exclude<View, { kind: 'nova' }>;
export const viewKey = (v: View) => (v.kind === 'nova' ? 'nova' : v.kind === 'thread' ? 'thread' : v.kind === 'pilot' ? `pilot ${v.who}` : v.kind === 'channel' ? `channel ${v.name}` : `person ${v.name}`);

/** One thing said in a room. `who` is "you", a Pilot's key, or a person's name. */
export interface Line {
  id: number;
  who: string;
  node: ReactNode;
  kind?: 'work' | 'note' | 'step' | 'diff' | 'ask' | 'receipt';
  /** How long a piece of work took, said once it is done. */
  took?: string;
  /** What a step came to: a count, a time, "Skipped". */
  note?: string;
  /** A step that did not happen. */
  off?: boolean;
  /** The answer to an approval, once it has one. */
  ok?: boolean;
  /** Opens the thread beside the chat. */
  thread?: string;
}
type Beat = Omit<Line, 'id'>;

/** What each hire says for itself, and the one job it can be shown doing here. */
const SAMPLES: Partial<Record<PilotKey, { hi: string; ask: string; doing: string; took: string; done: string }>> = {
  shipper: { hi: 'I build, test and ship code.', ask: 'Fix the refund form', doing: 'fixing the refund form', took: '6 min', done: 'Done. 14 tests passed. I skipped the phone check, and the receipt says so.' },
  scout: { hi: 'I find things out and say where I read them.', ask: 'What do people say about our pricing?', doing: 'reading 31 refund reports', took: '3 min', done: 'Three things come up: annual discounts, seat minimums and refunds. Each one links to where I read it.' },
  messenger: { hi: 'I keep your inbox moving.', ask: 'Clear my inbox', doing: 'going through your inbox', took: '4 min', done: 'Twelve replies are drafted and three are left for you. Nothing goes out without your OK.' },
  maker: { hi: 'I make screens, images and assets.', ask: 'Draft the launch banner', doing: 'drawing the launch banner', took: '5 min', done: 'Two versions are in the thread, both in your brand colours.' },
  writer: { hi: 'I write docs, posts and replies.', ask: 'Write this week’s changelog', doing: 'writing the changelog', took: '2 min', done: 'Drafted from the nine changes merged this week. It waits for your read.' },
  planner: { hi: 'I keep the plan and the calendar.', ask: 'Plan my week', doing: 'planning your week', took: '2 min', done: 'Four meetings moved and Friday afternoon is clear. Nothing is sent until you say so.' },
  'night-shift': { hi: 'I take the long jobs while you sleep.', ask: 'Run the full tests tonight', doing: 'queueing the full test run', took: '1 min', done: 'Queued for 01:00. The receipt will be here in the morning.' },
};

interface Plot {
  open: Beat[];
  /** The answer the composer offers. */
  offer: string;
  /** What comes back to the first message, and to any after it. */
  reply: (text: string, n: number) => Beat[];
  /** What follows the answer to an approval. */
  decided?: (ok: boolean) => Beat[];
  /** The room opens with all of it already said: it is a record, not a talk. */
  record?: boolean;
}

function plot(view: RoomView, setup: Setup): Plot {
  const first = (hiresOf(setup)[0] ?? 'nova') as PilotKey;
  const second = (hiresOf(setup)[1] ?? 'nova') as PilotKey;
  const plan = setup.plans.length ? planName(setup.plans[0]) : null;
  if (view.kind === 'thread') {
    const name = pilot(first).name;
    const full = setup.mode === 'full';
    const receipt = (ok: boolean | null): Beat => ({ who: first, kind: 'receipt', node: plan ?? 'Your plan', took: '3 min', note: '+6 -1', ok: ok ?? undefined });
    const again = 'Add the annual plan to the page';
    return {
      record: true,
      open: [
        { who: 'you', node: 'Deploy the pricing page' },
        { who: first, kind: 'work', node: '', took: '4 min' },
        { who: first, kind: 'step', node: 'Ran the tests', note: '14 passed' },
        { who: first, kind: 'step', node: 'Built the page', note: '41 s' },
        { who: first, kind: 'step', node: 'Checked the phone layout', note: 'Skipped', off: true },
        { who: first, kind: 'step', node: 'Deployed to production', note: setup.approved === false ? 'Declined' : 'Done', off: setup.approved === false },
        { who: first, node: setup.approved === false ? 'I left production as it was. Give me the next change when you are ready.' : 'It’s live. Give me the next change when you are ready.' },
      ],
      offer: again,
      reply: (text, n) =>
        n > 0
          ? [{ who: first, node: 'That is all I can show on this page. In Nova I would start on it.' }]
          : [
              ...(same(text, again) ? [] : [{ who: first, node: 'In Nova that starts a real run. Here I can show you one: adding the annual plan.' } as Beat]),
              { who: first, kind: 'work', node: `${name} is adding the annual plan`, took: '3 min' },
              { who: first, kind: 'step', node: 'Read 4 files', note: 'web/pricing' },
              { who: first, kind: 'diff', node: 'web/pricing/plans.ts', note: '+6 -1' },
              { who: first, kind: 'step', node: 'Ran the tests', note: '15 passed' },
              { who: first, kind: 'step', node: 'Built the page', note: '39 s' },
              ...(full
                ? [{ who: first, kind: 'step', node: 'Deployed to production', note: 'Done' } as Beat, { who: first, node: 'Deployed. You gave me full access, so I’m telling you after.' } as Beat, receipt(null)]
                : [{ who: first, kind: 'ask', node: 'Deploy the annual plan to production?' } as Beat]),
            ],
      decided: (ok) => [
        { who: first, kind: 'step', node: 'Deployed to production', note: ok ? 'Done' : 'Declined', off: !ok },
        { who: first, node: ok ? 'Deployed. The receipt has what ran and who said OK.' : 'Left as it was. The receipt says that too.' },
        receipt(ok),
      ],
    };
  }
  if (view.kind === 'pilot') {
    const s = SAMPLES[view.who] ?? SAMPLES.shipper!;
    const name = pilot(view.who).name;
    return {
      open: [
        { who: view.who, node: `Hi. I’m ${name}. ${s.hi}` },
        { who: view.who, node: `${plan ? `I run on your ${plan} plan` : 'I’ll run on the plan you add'}, and what I may do alone is set to ${setup.mode ? mode(setup.mode).label : 'Auto'}. Give me something.` },
      ],
      offer: s.ask,
      reply: (text, n) =>
        n > 0
          ? [{ who: view.who, node: 'That is all I can show on this page. In Nova I would start on it.' }]
          : [
              ...(same(text, s.ask) ? [] : [{ who: view.who, node: `In Nova that starts a real run. Here I can show you one: ${s.ask.replace(/^./, (c) => c.toLowerCase())}.` }]),
              { who: view.who, kind: 'work', node: `${name} is ${s.doing}`, took: s.took },
              { who: view.who, node: s.done },
            ],
    };
  }
  if (view.kind === 'channel' && view.name === 'general')
    return {
      open: [
        { who: 'Dana', node: 'Morning. Is the pricing page going out today?' },
        { who: first, node: 'It’s live. What ran and who said OK is in the thread.', thread: '2 replies' },
        {
          who: 'Sam',
          node: (
            <>
              Nice. <Mention who={second} /> can you pull what people said about the old pricing?
            </>
          ),
        },
        { who: second, node: 'On it. Back in a few minutes, with where I read each one.' },
      ],
      offer: 'Thanks, both',
      reply: () => [{ who: first, node: 'Any time. I’ll say here when the next one is ready.' }],
    };
  if (view.kind === 'channel')
    return {
      open: [
        { who: 'Priya', node: 'The launch email goes Thursday. Who has the draft?' },
        { who: second, node: 'I do. It’s waiting for your read, Priya.' },
        { who: 'Priya', node: 'Read it. Send it Thursday at ten.' },
        { who: 'note', kind: 'note', node: 'Priya OK’d it. Every device shows the same.' },
      ],
      offer: 'Looks good to me',
      reply: () => [{ who: second, node: 'Noted. It goes out Thursday at ten.' }],
    };
  if (view.name === 'Dana')
    return {
      open: [
        { who: 'Dana', node: 'Can your Pilot tell mine what you decided on refunds?' },
        { who: 'note', kind: 'note', node: 'Dana’s Scout asked Nova' },
        { who: 'nova', node: 'I shared one decision: annual plans get a full refund inside 30 days.' },
        { who: 'note', kind: 'note', node: 'Shared 1 of 3 that matched. The threads stayed with you.' },
      ],
      offer: 'Thanks, Nova',
      reply: () => [{ who: 'Dana', node: 'Got it. That is all I needed.' }],
    };
  return {
    open:
      view.name === 'Sam'
        ? [
            { who: 'Sam', node: 'I’m out from two. Can a Pilot watch the checkout for me?' },
            { who: first, node: 'I’ll watch it, Sam. If it needs a person I’ll ask whoever is here.' },
          ]
        : [
            { who: view.name, node: 'Could you look at the invoice wording when you’re back?' },
            { who: second, node: 'I put the two versions in the thread, so it is one read.' },
          ],
    offer: 'On it',
    reply: () => [{ who: view.name, node: 'Thank you.' }],
  };
}

const hiresOf = (setup: Setup): PilotKey[] => setup.jobs.map((j) => job(j).pilot);
const same = (a: string, b: string) => a.trim().toLowerCase().replace(/[^a-z0-9 ]/g, '') === b.toLowerCase().replace(/[^a-z0-9 ]/g, '');

/** What has been said in each room so far, kept while the visitor is elsewhere. */
export interface RoomStore {
  lines: Map<string, Line[]>;
  /** How many messages the visitor has sent in each room. */
  sent: Map<string, number>;
  /** What a room was still going to say when the visitor walked out of it. */
  pending: Map<string, Beat[]>;
}
export const emptyStore = (): RoomStore => ({ lines: new Map(), sent: new Map(), pending: new Map() });
let lineId = 0;

export function Room({ view, setup, store, onThread }: { view: RoomView; setup: Setup; store: RoomStore; onThread: () => void }) {
  const reduced = useReducedMotion();
  const key = viewKey(view);
  const p = plot(view, setup);
  const [lines, setLines] = useState<Line[]>(() => {
    // A record is there when the room opens.
    if (p.record && !store.lines.has(key)) store.lines.set(key, p.open.map((b) => ({ ...b, id: ++lineId })));
    return store.lines.get(key) ?? [];
  });
  const [typing, setTyping] = useState<string | null>(null);
  const [working, setWorking] = useState<number | null>(null);
  /** A room that has not spoken yet is about to. */
  const [busy, setBusy] = useState(() => !store.lines.has(key) || !!store.pending.get(key)?.length);
  const [draft, setDraft] = useState('');
  const input = useRef<HTMLInputElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  /** Beats not yet said. If the visitor leaves, the room keeps them and goes on from there on return. */
  const left = useRef<Beat[]>([]);
  /** Which run of the room is speaking: leaving it, or mounting it again, ends the run before. */
  const run = useRef(0);

  const put = (b: Beat) => {
    const line = { ...b, id: ++lineId };
    const next = [...(store.lines.get(key) ?? []), line];
    store.lines.set(key, next);
    setLines(next);
    return line.id;
  };
  const play = async (beats: Beat[]) => {
    const my = ++run.current;
    const mine = () => run.current === my;
    left.current = [...beats];
    setBusy(true);
    const pause = (ms: number) => new Promise<void>((ok) => window.setTimeout(ok, reduced ? 0 : ms));
    while (left.current.length && mine()) {
      const b = left.current[0];
      if (b.kind === 'work') {
        left.current.shift();
        setWorking(put(b));
        await pause(2200);
        if (mine()) setWorking(null);
        continue;
      }
      if (b.kind === 'step' || b.kind === 'diff' || b.kind === 'ask' || b.kind === 'receipt') {
        // A step lands by itself: nobody types it.
        await pause(b.kind === 'diff' ? 900 : 640);
        if (!mine()) return;
        left.current.shift();
        put(b);
        continue;
      }
      if (b.kind !== 'note') setTyping(b.who);
      await pause(b.kind === 'note' ? 420 : 820);
      if (!mine()) return;
      setTyping(null);
      left.current.shift();
      put(b);
      await pause(260);
    }
    if (mine()) setBusy(false);
  };

  useEffect(() => {
    const pending = store.pending.get(key);
    store.pending.delete(key);
    if (!store.lines.has(key) && !pending) store.lines.set(key, []), void play(p.open);
    else if (pending?.length) void play(pending);
    if (window.matchMedia('(hover: hover)').matches) input.current?.focus({ preventScroll: true });
    return () => {
      run.current += 1;
      store.pending.set(key, left.current);
      left.current = [];
    };
    // A room is mounted once for its key: the plot it opens with does not change under it.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, []);
  useLayoutEffect(() => {
    const el = scroller.current;
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: reduced ? 'instant' : 'smooth' });
  }, [lines.length, typing, reduced]);

  /** An approval that still waits for its answer. */
  const asking = lines.find((l) => l.kind === 'ask' && l.ok === undefined);
  const offer = asking ? 'Approve' : p.offer;
  const decide = (ok: boolean) => {
    if (busy || !asking || !p.decided) return;
    const next = (store.lines.get(key) ?? []).map((l) => (l.id === asking.id ? { ...l, ok } : l));
    store.lines.set(key, next);
    setLines(next);
    void play(p.decided(ok));
  };
  const send = () => {
    if (busy) return;
    const text = draft.trim() || offer;
    if (asking) {
      const ok = readDecision(text);
      setDraft('');
      if (ok !== null) decide(ok);
      return;
    }
    const n = store.sent.get(key) ?? 0;
    store.sent.set(key, n + 1);
    setDraft('');
    put({ who: 'you', node: text });
    void play(p.reply(text, n));
  };

  const dm = view.kind === 'pilot' || view.kind === 'thread';
  return (
    <>
      <div className="hl-scroll" ref={scroller}>
        <div className="hl-feed" role="log" aria-live="polite">
          {groups(lines).map((g) =>
            g[0].kind === 'note' ? (
              g.map((l) => (
                <p className="hl-said hl-in" key={l.id}>
                  {l.node}
                </p>
              ))
            ) : (
              <div className="nv-turn" data-from={g[0].who === 'you' ? 'you' : 'pilot'} key={g[0].id}>
                {g[0].who !== 'you' && !dm && <Who who={g[0].who} />}
                {g.map((l) =>
                  l.kind === 'work' ? (
                    <WorkingLine live={working === l.id} key={l.id}>
                      {working === l.id ? l.node : `Worked for ${l.took}`}
                    </WorkingLine>
                  ) : l.kind === 'step' ? (
                    <p className="hl-step hl-in" key={l.id} data-off={l.off}>
                      <Icon name={l.off ? 'x' : 'check'} size={16} />
                      <span>{l.node}</span>
                      <span className="t-mono">{l.note}</span>
                    </p>
                  ) : l.kind === 'diff' ? (
                    <div className="hl-diff hl-in" key={l.id}>
                      <p>
                        <Icon name="file-text" size={16} />
                        <span className="t-mono">{l.node}</span>
                        <span className="t-mono">{l.note}</span>
                      </p>
                      <pre>
                        {DIFF.map(([sign, code]) => (
                          <code key={code} data-sign={sign}>
                            {sign} {code}
                          </code>
                        ))}
                      </pre>
                    </div>
                  ) : l.kind === 'ask' ? (
                    l.ok === undefined ? (
                      <div className="nv-approval hl-in" key={l.id}>
                        <p className="nv-ask">
                          <Icon name="hand" size={18} />
                          {l.node}
                        </p>
                        <div className="nv-decide">
                          <button type="button" className="btn btn-fill btn-decides" onClick={() => decide(true)}>
                            Approve
                          </button>
                          <button type="button" className="btn btn-line btn-decides" onClick={() => decide(false)}>
                            Decline
                          </button>
                        </div>
                      </div>
                    ) : (
                      <span className="mark hl-in" key={l.id} tabIndex={0}>
                        {l.ok ? 'OK’d' : 'Declined'}
                        <span className="mark-who">{l.ok ? 'OK’d by you, just now' : 'Declined by you, just now'}</span>
                      </span>
                    )
                  ) : l.kind === 'receipt' ? (
                    <article className="nv-receipt hl-in" key={l.id}>
                      <h4>Receipt</h4>
                      <dl>
                        <dt>Ran on</dt>
                        <dd>{l.node}</dd>
                        <dt>Time</dt>
                        <dd>{l.took}</dd>
                        <dt>Changed</dt>
                        <dd>{l.note}</dd>
                        <dt>Said OK</dt>
                        <dd>{l.ok === undefined ? 'Not asked' : l.ok ? 'You' : 'Nobody'}</dd>
                      </dl>
                    </article>
                  ) : (
                    <div className="hl-line hl-in" key={l.id}>
                      <p className="nv-bub">{l.node}</p>
                      {l.thread && (
                        <button type="button" className="hl-replies" onClick={onThread}>
                          <Icon name="chat" size={14} />
                          {l.thread}
                        </button>
                      )}
                    </div>
                  ),
                )}
              </div>
            ),
          )}
          {typing && (
            <div className="nv-turn" data-from="pilot">
              {!dm && <Who who={typing} />}
              <p className="nv-bub">
                <Eyes />
              </p>
            </div>
          )}
        </div>
      </div>
      <footer className="hl-foot">
        <Composer inputRef={input} draft={draft} onDraft={setDraft} offer={offer} onSend={send} busy={busy} keys label={`Message ${view.kind === 'pilot' ? pilot(view.who).name : view.kind === 'thread' ? 'the thread' : view.name}`} />
      </footer>
    </>
  );
}

/** The one change the thread shows being made. */
const DIFF: ['+' | '-', string][] = [
  ['-', 'export const PLANS = [monthly];'],
  ['+', 'export const PLANS = [monthly, annual];'],
  ['+', 'annual.price = monthly.price * 10;'],
  ['+', 'annual.refund = { full: 30 };'],
];

/** Who is speaking, over their first bubble: a Pilot's face or a person's initial, and the name. */
function Who({ who }: { who: string }) {
  const person = TEAMMATES.find((t) => t.name === who);
  return (
    <span className="hl-who">
      {person ? <Person name={person.name} hex={person.hex} size={20} /> : <Face who={who as PilotKey} size={20} />}
      {person ? person.name : pilot(who as PilotKey).name}
    </span>
  );
}

/** Lines in a row from one speaker read as one turn. A note stands alone. */
function groups(lines: Line[]): Line[][] {
  const out: Line[][] = [];
  for (const l of lines) {
    const last = out[out.length - 1];
    if (last && last[0].who === l.who && l.kind !== 'note' && last[0].kind !== 'note') last.push(l);
    else out.push([l]);
  }
  return out;
}

interface ComposerProps {
  inputRef: React.RefObject<HTMLInputElement | null>;
  draft: string;
  onDraft: (v: string) => void;
  offer: string;
  onSend: () => void;
  busy: boolean;
  big?: boolean;
  label?: string;
  /** True where nothing else listens for Enter: the box sends on it by itself. */
  keys?: boolean;
}
/** The composer: a plus, the line, a mic, and the one filled circle. Empty, it offers an answer. */
export function Composer({ inputRef, draft, onDraft, offer, onSend, busy, big, label = 'Message Nova', keys }: ComposerProps) {
  return (
    <div className="nv-composer hl-composer" data-big={big}>
      <span className="nv-round" aria-hidden="true">
        <Icon name="plus" size={20} />
      </span>
      <input ref={inputRef} value={draft} onChange={(e) => onDraft(e.target.value)} onKeyDown={keys ? (e) => e.key === 'Enter' && (e.preventDefault(), onSend()) : undefined} placeholder={offer} aria-label={label} maxLength={160} autoComplete="off" spellCheck={false} enterKeyHint="send" />
      <span className="nv-round" aria-hidden="true">
        <Icon name="mic" size={20} />
      </span>
      <button type="button" className="nv-round nv-send" onClick={onSend} disabled={busy} aria-label="Send">
        <Icon name="arrow-up" size={20} />
      </button>
    </div>
  );
}

/** The thread beside the chat: the one run the setup showed, step by step, and its receipt. */
export function ThreadPane({ setup }: { setup: Setup }) {
  const who = hiresOf(setup)[0] ?? 'nova';
  const ok = setup.approved;
  const steps: [string, string][] = [
    ['Ran the tests', '14 passed'],
    ['Built the page', '41 s'],
    ['Checked the phone layout', 'Skipped'],
    ['Deployed to production', ok === false ? 'Declined' : ok ? 'Done' : 'Waits for you'],
  ];
  return (
    <div className="hl-thread">
      <p className="hl-who">
        <Face who={who} size={20} />
        {pilot(who).name}
        <span className="t-mono">feat/pricing</span>
      </p>
      <h4>Deploy the pricing page</h4>
      <ol>
        {steps.map(([what, note]) => (
          <li key={what} data-off={note === 'Skipped' || note === 'Declined' || note === 'Waits for you'}>
            <Icon name={note === 'Waits for you' ? 'hand' : note === 'Skipped' || note === 'Declined' ? 'x' : 'check'} size={16} />
            <span>{what}</span>
            <span className="t-mono">{note}</span>
          </li>
        ))}
      </ol>
      <article className="nv-receipt">
        <h4>Receipt</h4>
        <dl>
          <dt>Ran on</dt>
          <dd>{setup.plans.length ? planName(setup.plans[0]) : 'Your plan'}</dd>
          <dt>Time</dt>
          <dd>4 min</dd>
          <dt>Changed</dt>
          <dd>+5 -2</dd>
          <dt>Said OK</dt>
          <dd>{setup.mode === 'full' ? 'Not asked' : ok ? 'You' : ok === false ? 'Nobody' : 'Waiting'}</dd>
        </dl>
      </article>
    </div>
  );
}
