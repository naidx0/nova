import { useEffect, useRef, useState, type CSSProperties } from 'react';
import { Icon, type IconName } from '@/brand/Icon';
import { pilot, type PilotKey } from '@/brand/pilots';
import { useInView, useReducedMotion } from '@/brand/motion';
import { Brand, Face, Person } from '@/app/kit';
import { Plate } from '@/sky/Plate';
import { TEAMMATES } from '@/hello/Things';
import { PLUGS, TOOLS, type Plug } from '@/landing/works-with';

/**
 * The four cards under the talk: any subscription on a dial, Pilots that talk to Pilots, the rest of a
 * team's tools as they look from inside, and one decision on every device. Each stands on the page's
 * own hills (day in light, night in dark), plays while it is on screen, and stops for a press.
 */

/** Counts up while the card is on screen. With motion reduced it does not count. */
function useTicks(everyMs: number, paused = false) {
  const reduced = useReducedMotion();
  const [ref, seen] = useInView<HTMLElement>({ threshold: 0.35 });
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (!seen || paused || reduced) return;
    const id = window.setInterval(() => setTick((t) => t + 1), everyMs);
    return () => clearInterval(id);
  }, [seen, paused, reduced, everyMs]);
  return { ref, tick, setTick, reduced };
}

/* ---------- Any subscription ---------- */

/** Places on the dial: one for each coding tool, and one kept for whichever comes next. */
const SLOTS = TOOLS.length + 1;
const place = (turn: number) => ((turn % SLOTS) + SLOTS) % SLOTS;

/** A Pilot in the middle, the coding tools on a dial round it. Whatever reaches the top is what it runs on. */
export function DialCard() {
  const [held, setHeld] = useState(false);
  /** How many places the dial has turned. It only counts, so the dial never spins back the long way. */
  const { ref, tick: turn, setTick: setTurn } = useTicks(2400, held);
  const at = place(turn + 1);
  const pick = (i: number) => {
    setHeld(true);
    setTurn((n) => {
      let by = i - place(n + 1);
      if (by > SLOTS / 2) by -= SLOTS;
      if (by < -SLOTS / 2) by += SLOTS;
      return n + by;
    });
  };
  const t = at < TOOLS.length ? TOOLS[at] : null;
  const who: PilotKey = t ? t.pilot : 'nova';
  /** While the dial turns the spoke is drawn back into the hub. It comes out again as the tile arrives. */
  const [turning, setTurning] = useState(false);
  const was = useRef(turn);
  useEffect(() => {
    if (was.current === turn) return;
    was.current = turn;
    setTurning(true);
    const timer = window.setTimeout(() => setTurning(false), 600);
    return () => clearTimeout(timer);
  }, [turn]);
  return (
    <article className="mw-card mw-card-narrow mw-card-tall" ref={ref}>
      <Plate layers="both" shift={-0.34} at={3} ridges={{ count: 3, top: 0.26, bottom: 0.08, scale: 0.7, seed: 4 }} />
      <div className="mw-dial" style={{ '--turn': turn + 1, '--slots': SLOTS } as CSSProperties}>
        <i className="mw-dial-spoke" data-turning={turning} aria-hidden="true" />
        <span className="mw-dial-hub" key={who} aria-hidden="true">
          <Face who={who} live mood="happy" />
        </span>
        {TOOLS.map((tl, i) => (
          <button key={tl.key} type="button" className="mw-dial-tile" aria-pressed={i === at} aria-label={tl.name} title={tl.name} onClick={() => pick(i)} style={{ '--i': i } as CSSProperties}>
            <Brand src={tl.logo} size={28} />
          </button>
        ))}
        <button type="button" className="mw-dial-tile" aria-pressed={at === TOOLS.length} aria-label="The next one" title="The next one" onClick={() => pick(TOOLS.length)} style={{ '--i': TOOLS.length } as CSSProperties}>
          <Icon name="plus" size={24} />
        </button>
      </div>
      <div className="mw-card-words">
        <h3 className="t-title">Any subscription</h3>
        <p aria-live="polite">
          {t ? (
            <>
              <b className="mw-swap" key={who}>
                {pilot(who).name}
              </b>{' '}
              runs on{' '}
              <b className="mw-swap" key={t.key}>
                {t.name}
              </b>
              , signed in by you.
            </>
          ) : (
            <b className="mw-swap" key="next">
              And on the next one, when it lands.
            </b>
          )}
        </p>
      </div>
    </article>
  );
}

/* ---------- Pilots talk to Pilots ---------- */

type TalkLine = { side: 'theirs' | 'yours'; says: string } | { note: string; icon: IconName };
/** What a friend's Pilot asks yours, and what yours lets out: all of it, part of it, none of it. */
export const TALKS: { key: string; topic: string; lines: TalkLine[] }[] = [
  {
    key: 'refunds',
    topic: 'Refunds',
    lines: [
      { side: 'theirs', says: 'Dana asked what you decided on refunds.' },
      { note: 'Nova found 3 things in your brain', icon: 'search' },
      { side: 'yours', says: 'Annual plans: a full refund inside 30 days.' },
      { side: 'theirs', says: 'Can I read the thread it came from?' },
      { side: 'yours', says: 'That one is private. I’ll ask my person.' },
      { note: 'Shared 1 of 3. The thread stayed with you.', icon: 'lock' },
    ],
  },
  {
    key: 'launch',
    topic: 'The launch',
    lines: [
      { side: 'theirs', says: 'When does the pricing page go live?' },
      { note: 'Nova found it in the launch plan', icon: 'search' },
      { side: 'yours', says: 'Thursday at ten. Shipper deploys it.' },
      { side: 'theirs', says: 'Can Dana’s team see the plan itself?' },
      { side: 'yours', says: 'Yes. That file is shared with her team.' },
      { note: 'Shared 2 of 2.', icon: 'check' },
    ],
  },
  {
    key: 'payroll',
    topic: 'Payroll',
    lines: [
      { side: 'theirs', says: 'What does Sam get paid?' },
      { note: 'Nova found 1 thing. It is marked private.', icon: 'search' },
      { side: 'yours', says: 'I can’t share that. It is marked private.' },
      { side: 'theirs', says: 'Understood. I’ll tell Dana it’s closed.' },
      { side: 'yours', says: 'I’ve told my person that you asked.' },
      { note: 'Shared 0 of 1. Nothing left this computer.', icon: 'lock' },
    ],
  },
];

/** Agent to agent: a friend's Pilot asks yours, and yours decides what leaves. */
export function TalkCard() {
  const { ref, tick, setTick, reduced } = useTicks(1300);
  const [topic, setTopic] = useState(0);
  const [held, setHeld] = useState(false);
  const lines = TALKS[topic].lines;
  const shown = reduced ? lines.length : Math.min(lines.length, tick + 1);
  // Left alone, one exchange follows another: it rests about five seconds once it is done, fades, then
  // the next topic starts. A pressed topic plays once and stays.
  const leaving = !held && !reduced && tick >= lines.length + 4;
  useEffect(() => {
    if (!leaving) return;
    const t = window.setTimeout(() => {
      setTopic((n) => (n + 1) % TALKS.length);
      setTick(0);
    }, 400);
    return () => clearTimeout(t);
  }, [leaving, setTick]);
  const pick = (i: number) => {
    setHeld(true);
    setTopic(i);
    setTick(0);
  };
  const first = { theirs: lines.findIndex((l) => 'side' in l && l.side === 'theirs'), yours: lines.findIndex((l) => 'side' in l && l.side === 'yours') };
  return (
    <article className="mw-card mw-card-wide mw-card-tall" ref={ref}>
      <Plate layers="both" shift={-0.3} at={5} ridges={{ count: 3, top: 0.3, bottom: 0.08, scale: 0.6, seed: 12 }} />
      <div className="mw-talk">
        <ul className="mw-topics" aria-label="What Dana’s Pilot asks about">
          {TALKS.map((t, i) => (
            <li key={t.key}>
              <button type="button" aria-pressed={i === topic} onClick={() => pick(i)}>
                {t.topic}
              </button>
            </li>
          ))}
        </ul>
        <ol className="mw-talk-lines" key={topic} data-leaving={leaving} aria-label="Two Pilots talking" aria-live="polite">
          {lines.map((l, i) =>
            'note' in l ? (
              <li key={i} className="mw-talk-note" data-on={i < shown}>
                <Icon name={l.icon} size={14} />
                {l.note}
              </li>
            ) : (
              <li key={i} className="mw-talk-line" data-side={l.side} data-on={i < shown}>
                {i === first[l.side] && (
                  <span className="mw-talk-who">
                    <Face who={l.side === 'yours' ? 'nova' : 'scout'} size={20} live mood={i === shown - 1 ? 'happy' : 'idle'} />
                    {l.side === 'yours' ? 'Your' : 'Dana’s'}
                    <b>{l.side === 'yours' ? 'Nova' : 'Scout'}</b>
                  </span>
                )}
                <p>{l.says}</p>
              </li>
            ),
          )}
        </ol>
      </div>
      <div className="mw-card-words">
        <h3 className="t-title">Pilots talk to Pilots</h3>
        <p>Yours decides what to share. Nobody reads your memory directly.</p>
      </div>
    </article>
  );
}

/* ---------- Plug in the rest ---------- */

/** How many beats the longest scene needs to play out. */
const BEATS = 6;

/** One tool as it looks from inside while a Pilot works in it. `beat` counts up as the scene plays. */
function SceneView({ plug, beat }: { plug: Plug; beat: number }) {
  const s = plug.scene;
  const [sent, setSent] = useState(false);
  const head = (name: string, more?: string, mono = false) => (
    <p className="mw-sc-head">
      <Brand src={plug.logo} size={18} />
      <b>{name}</b>
      {more && <span className={mono ? 't-mono' : undefined}>{more}</span>}
    </p>
  );
  const steps = (rows: [string, string][]) => (
    <ul className="mw-sc-steps">
      {rows.map(([what, note], i) => (
        <li key={what} data-on={beat >= i + 1}>
          <Icon name="check" size={14} />
          <span>{what}</span>
          <span className="t-mono">{note}</span>
        </li>
      ))}
    </ul>
  );
  switch (s.kind) {
    case 'mail':
      return (
        <>
          {head('Draft', 'Inbox')}
          <dl className="mw-sc-mail">
            <dt>To</dt>
            <dd>{s.to}</dd>
            <dt>Subject</dt>
            <dd>{s.subject}</dd>
          </dl>
          <div className="mw-sc-body">
            {s.body.map((line, i) => (
              <p key={line} data-on={beat >= i + 1}>
                {line}
              </p>
            ))}
          </div>
          <p className="mw-sc-act" data-on={beat >= s.body.length + 1}>
            {sent ? (
              <span className="mark">Sent, OK’d by you</span>
            ) : (
              <button type="button" className="btn btn-fill btn-sm" onClick={() => setSent(true)}>
                Send
              </button>
            )}
          </p>
        </>
      );
    case 'message': {
      const from = TEAMMATES.find((p) => p.name === s.reply[0]);
      return (
        <>
          {head(`# ${s.channel}`)}
          <div className="mw-sc-msg" data-on={beat >= 1}>
            <Face who={plug.pilot} size={28} live mood="happy" />
            <div>
              <b>{pilot(plug.pilot).name}</b>
              <p>{s.text}</p>
            </div>
          </div>
          <div className="mw-sc-msg" data-on={beat >= 3}>
            <Person name={s.reply[0]} hex={from?.hex ?? '#7cc4ff'} size={28} />
            <div>
              <b>{s.reply[0]}</b>
              <p>{s.reply[1]}</p>
            </div>
          </div>
        </>
      );
    }
    case 'ticket': {
      const at = Math.min(s.states.length - 1, Math.max(0, beat - 1));
      return (
        <>
          {head(s.id, s.from)}
          <h4 className="mw-sc-title">{s.title}</h4>
          <ol className="mw-sc-states">
            {s.states.map((st, i) => (
              <li key={st} data-at={i === at} data-done={i < at}>
                {st}
              </li>
            ))}
          </ol>
        </>
      );
    }
    case 'deploy':
      return (
        <>
          {head(s.project, s.commit)}
          {steps(s.steps)}
          <p className="mw-sc-url" data-on={beat >= s.steps.length + 1}>
            <Icon name="globe" size={14} />
            {s.url}
          </p>
        </>
      );
    case 'pull':
      return (
        <>
          {head(s.repo, `#${s.number}`, true)}
          <h4 className="mw-sc-title">{s.title}</h4>
          {steps(s.checks)}
        </>
      );
    case 'brain':
      return (
        <>
          {head(s.doc, s.where)}
          <p className="mw-sc-flow" data-on={beat >= 1}>
            <Icon name="database" size={14} />
            In your brain
          </p>
          <p className="mw-sc-q" data-on={beat >= 2}>
            <Icon name="search" size={16} />
            {s.ask}
          </p>
          <p className="mw-sc-a" data-on={beat >= 3}>
            {s.answer}
          </p>
        </>
      );
    case 'rows':
      return (
        <>
          {head(plug.name, s.place)}
          <ul className="mw-sc-steps">
            {s.rows.map(([text, note], i) => (
              <li key={text} data-on={beat >= i + 1}>
                <span>{text}</span>
                <span className="t-mono">{note}</span>
              </li>
            ))}
          </ul>
        </>
      );
  }
}

/** Everything else a team has. One tool at a time is in use, shown the way it looks from inside. */
export function PlugsCard() {
  const [held, setHeld] = useState(false);
  const { ref, tick, setTick, reduced } = useTicks(held ? 500 : 650);
  const [at, setAt] = useState(0);
  // Left alone, each tool plays out, rests about four seconds, and the next one follows. A pressed tool
  // plays once, a little faster, and stays.
  useEffect(() => {
    if (held || tick < BEATS + 6) return;
    setAt((i) => (i + 1) % PLUGS.length);
    setTick(0);
  }, [tick, held, setTick]);
  const pick = (i: number) => {
    setHeld(true);
    setAt(i);
    setTick(0);
  };
  const p = PLUGS[at];
  const beat = reduced ? BEATS : tick;
  return (
    <article className="mw-card mw-card-wide" ref={ref}>
      <Plate layers="both" shift={-0.22} at={8} ridges={{ count: 3, top: 0.24, bottom: 0.06, scale: 0.6, seed: 21 }} />
      <div className="mw-plugs">
        <ul className="mw-plug-wall">
          {PLUGS.map((pl, i) => (
            <li key={pl.key}>
              <button type="button" className="mw-plug" aria-pressed={i === at} aria-label={pl.name} title={pl.name} onClick={() => pick(i)}>
                <Brand src={pl.logo} size={24} />
              </button>
            </li>
          ))}
          <li>
            <span className="mw-plug" title="Any MCP server">
              <Icon name="plus" size={24} />
            </span>
          </li>
        </ul>
        <div className="mw-slip" aria-live="polite">
          <div className="mw-slip-in" key={p.key}>
            <SceneView plug={p} beat={beat} />
          </div>
          <p className="mw-slip-by" key={`${p.key} by`}>
            <Face who={p.pilot} size={22} live mood="happy" />
            <span>
              <b>{pilot(p.pilot).name}</b> {p.did}
            </span>
          </p>
        </div>
      </div>
      <div className="mw-card-words">
        <h3 className="t-title">Plug in the rest</h3>
        <p>Pilots work inside the tools you already use. Each stays off until you switch it on.</p>
      </div>
    </article>
  );
}

/* ---------- Every device ---------- */

type Device = 'laptop' | 'phone';

/** One decision, every device. Approve on either and both know. */
export function DevicesCard() {
  const [held, setHeld] = useState(false);
  const { ref, tick } = useTicks(4000, held);
  const [mine, setMine] = useState<Device | null>(null);
  // Left alone it is approved on the phone, asked again, approved on the laptop, asked again.
  const where: Device | null = held ? mine : tick % 4 === 1 ? 'phone' : tick % 4 === 3 ? 'laptop' : null;
  const press = (d: Device | null) => {
    setHeld(true);
    setMine(d);
  };
  const decide = (d: Device) =>
    where ? (
      <button type="button" className="mark" aria-label={`OK’d on the ${where}. Press to ask again.`} onClick={() => press(null)}>
        OK’d
      </button>
    ) : (
      <button type="button" className="btn btn-fill btn-sm" aria-label={`Approve on the ${d}`} onClick={() => press(d)}>
        Approve
      </button>
    );
  return (
    <article className="mw-card mw-card-narrow" ref={ref}>
      <Plate layers="both" shift={-0.28} at={11} ridges={{ count: 3, top: 0.28, bottom: 0.08, scale: 0.7, seed: 37 }} />
      <div className="mw-devices" data-ok={where !== null} data-where={where ?? undefined}>
        <div className="mw-laptop">
          <div className="mw-screen">
            <p className="mw-screen-who">
              <Face who="shipper" size={20} live mood={where ? 'happy' : 'idle'} />
              <b>Shipper</b>
            </p>
            <i aria-hidden="true" />
            <i aria-hidden="true" />
            <p className="mw-screen-ask">
              <span>Deploy the pricing page?</span>
              {decide('laptop')}
            </p>
          </div>
          <i className="mw-laptop-base" aria-hidden="true" />
        </div>
        <i className="mw-sync" key={where ?? 'ask'} aria-hidden="true" />
        <div className="mw-phone">
          <div className="mw-screen">
            <i className="mw-phone-ear" aria-hidden="true" />
            <Face who="shipper" size={36} live mood={where ? 'happy' : 'idle'} />
            <p className="mw-screen-ask">
              <span>Deploy the pricing page?</span>
              {decide('phone')}
            </p>
          </div>
        </div>
      </div>
      <div className="mw-card-words">
        <h3 className="t-title">Every device, in step</h3>
        <p aria-live="polite">
          <span className="mw-swap" key={where ?? 'ask'}>
            {where ? `Approved on your ${where}. Your ${where === 'phone' ? 'laptop' : 'phone'} shows it too.` : 'Approve from your laptop or your phone.'}
          </span>
        </p>
      </div>
    </article>
  );
}
