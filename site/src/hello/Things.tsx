import { useEffect, useMemo, useState, type CSSProperties } from 'react';
import { Icon } from '@/brand/Icon';
import { pilot, type PilotKey } from '@/brand/pilots';
import { useReducedMotion } from '@/brand/motion';
import { Brand, Face, Person } from '@/app/kit';
import { TOOLS } from '@/landing/works-with';
import { DOCS, ask } from '@/landing/corpus';
import { MODES, job, mode, planName, source, type Setup } from './script';

/**
 * The thing beside the talk. Each answer the visitor gives opens one of these in the pane on the
 * right: the part of Nova that answer just set up, drawn the way the app draws it.
 */
export type ThingKey = 'models' | 'room' | 'badges' | 'brain' | 'rules' | 'board';

export const THING_NAME: Record<ThingKey, string> = { models: 'Models', room: 'Members', badges: 'Pilots', brain: 'Brain', rules: 'Approvals', board: 'Mission Control' };

export const TEAMMATES = [
  { name: 'Dana', hex: '#12a594', may: 'Approves code' },
  { name: 'Sam', hex: '#ff7a1a', may: 'Approves spend' },
  { name: 'Priya', hex: '#27408f', may: 'Member' },
] as const;

/** Counts up to `to` once, so a number arrives instead of appearing. */
function useCount(to: number, ms: number, on: boolean): number {
  const reduced = useReducedMotion();
  const [n, setN] = useState(0);
  useEffect(() => {
    if (!on) return setN(0);
    if (reduced) return setN(to);
    const t0 = performance.now();
    let raf = 0;
    const tick = () => {
      const k = Math.min(1, (performance.now() - t0) / ms);
      setN(Math.round(to * (1 - (1 - k) ** 3)));
      if (k < 1) raf = requestAnimationFrame(tick);
    };
    raf = requestAnimationFrame(tick);
    return () => cancelAnimationFrame(raf);
  }, [to, ms, on, reduced]);
  return n;
}

/** The plans, as the Models page lists them: each signed in by the person, each with its own meter. */
function Models({ setup }: { setup: Setup }) {
  const [on, setOn] = useState(0);
  useEffect(() => {
    if (on >= setup.plans.length) return;
    const id = window.setTimeout(() => setOn((n) => n + 1), on === 0 ? 420 : 260);
    return () => clearTimeout(id);
  }, [on, setup.plans.length]);
  if (!setup.plans.length && !setup.ownTool)
    return (
      <div className="nv-setrow">
        <span className="nv-two">
          <b>No plan yet</b>
          <span>Add one when you have it. Any of these works.</span>
        </span>
        <span className="hl-logos">
          {TOOLS.slice(0, 5).map((t) => (
            <Brand key={t.key} src={t.logo} size={18} />
          ))}
        </span>
      </div>
    );
  return (
    <>
      {setup.plans.map((k, i) => {
        const t = TOOLS.find((x) => x.key === k)!;
        return (
          <div className="nv-setrow hl-in" key={k} style={{ animationDelay: `${i * 90}ms` }}>
            <Brand src={t.logo} size={24} />
            <span className="nv-two">
              <b>{t.name}</b>
              <span>Your plan, signed in by you</span>
            </span>
            <span className="nv-toggle" data-on={i < on} aria-hidden="true" />
          </div>
        );
      })}
      {setup.ownTool && (
        <div className="nv-setrow hl-in">
          <span className="hl-add">
            <Icon name="plus" size={18} />
          </span>
          <span className="nv-two">
            <b>The next one</b>
            <span>New tools are added as they come out</span>
          </span>
        </div>
      )}
      <p className="hl-note">
        <Icon name="key" size={16} />
        Nova never reads your tokens. It starts the tool; the tool signs in.
      </p>
    </>
  );
}

/** Who is in the room. One person gets the same room a company gets. */
function Room({ setup }: { setup: Setup }) {
  const team = setup.team === 'team';
  return (
    <>
      <div className="nv-setrow hl-in">
        <Person name="You" hex="#7cc4ff" size={32} />
        <span className="nv-two">
          <b>You</b>
          <span>Owner. Can approve anything</span>
        </span>
      </div>
      {team &&
        TEAMMATES.map((p, i) => (
          <div className="nv-setrow hl-in" key={p.name} style={{ animationDelay: `${(i + 1) * 90}ms` }}>
            <Person name={p.name} hex={p.hex} size={32} />
            <span className="nv-two">
              <b>{p.name}</b>
              <span>{p.may}</span>
            </span>
          </div>
        ))}
      <div className="nv-setrow hl-in" style={{ animationDelay: `${team ? 360 : 90}ms` }}>
        <span className="hl-add">
          <Icon name="plus" size={18} />
        </span>
        <span className="nv-two">
          <b>{team ? 'Invite the rest' : 'Add a person'}</b>
          <span>{team ? 'With a code. No account to make.' : 'Any time. Nothing moves when they join.'}</span>
        </span>
      </div>
    </>
  );
}

/** A badge for each hire: its job, what it runs on, how much it may do alone. */
function Badges({ setup, hires }: { setup: Setup; hires: PilotKey[] }) {
  const runs = setup.plans.length ? setup.plans : null;
  return (
    <div className="hl-badges">
      {hires.map((who, i) => (
        <article className="nv-badge hl-in" key={who} style={{ animationDelay: `${i * 140}ms` }}>
          <div className="nv-badge-top">
            <Face who={who} live mood={i === 0 ? 'happy' : 'idle'} />
            <div>
              <h4>{pilot(who).name}</h4>
              <p>{pilot(who).does}</p>
            </div>
          </div>
          <dl>
            <dt>Runs on</dt>
            <dd>{runs ? planName(runs[i % runs.length]) : 'Your plan'}</dd>
            <dt>May do alone</dt>
            <dd>{setup.mode ? mode(setup.mode).label : 'You decide next'}</dd>
            <dt>Joined</dt>
            <dd>Today</dd>
          </dl>
        </article>
      ))}
    </div>
  );
}

const LAYERS = ['You', 'Workspace', 'Project', 'Chat', 'Pilot'];

/** The import, then one question asked of what came in. */
function BrainThing({ setup }: { setup: Setup }) {
  const reduced = useReducedMotion();
  const rows = setup.sources.map(source);
  const total = rows.reduce((n, s) => n + s.docs, 0);
  const [go, setGo] = useState(false);
  const [asked, setAsked] = useState(false);
  useEffect(() => {
    const a = window.setTimeout(() => setGo(true), 120);
    const b = window.setTimeout(() => setAsked(true), reduced ? 0 : 2600);
    return () => (clearTimeout(a), clearTimeout(b));
  }, [reduced]);
  const count = useCount(total, 2000, go);
  const hit = useMemo(() => ask('What did we decide about refunds?').hits[0] ?? { doc: DOCS[0] }, []);
  return (
    <>
      {rows.map((s, i) => (
        <div className="nv-setrow hl-src" key={s.key} style={{ '--i': i } as CSSProperties}>
          <Brand src={s.logo} size={24} />
          <span className="nv-two">
            <b>{s.name}</b>
            <span className="nv-bar">
              <i style={{ width: go ? '100%' : '0%', transitionDelay: `${i * 160}ms`, transitionDuration: '1400ms' }} />
            </span>
          </span>
          <span className="t-mono">{s.docs}</span>
        </div>
      ))}
      {setup.otherMemory && (
        <div className="nv-setrow">
          <span className="hl-add">
            <Icon name="plug" size={18} />
          </span>
          <span className="nv-two">
            <b className="hl-cap">{setup.otherMemory}</b>
            <span>Comes in through its connector</span>
          </span>
        </div>
      )}
      <div className="hl-db">
        <Icon name="database" size={20} />
        <span className="nv-two">
          <b>brain.db</b>
          <span>One file, on your disk</span>
        </span>
        <span className="t-mono">{rows.length ? count.toLocaleString('en-US') : 'empty'}</span>
      </div>
      {asked && rows.length > 0 && (
        <div className="hl-recall hl-in">
          <p className="hl-recall-q">
            <Icon name="search" size={16} />
            What did we decide about refunds?
          </p>
          <p className="hl-recall-a">{hit.doc.text}</p>
          <p className="hl-recall-by">
            {hit.doc.place}, {hit.doc.by}, {hit.doc.when}
          </p>
        </div>
      )}
      <ul className="hl-layers" aria-label="The five layers of memory">
        {LAYERS.map((l) => (
          <li key={l}>{l}</li>
        ))}
      </ul>
    </>
  );
}

/** The three ways to approve, the chosen one marked, and the receipt of the run that showed it. */
function Rules({ setup, hires }: { setup: Setup; hires: PilotKey[] }) {
  const who = hires[0] ?? 'nova';
  const done = setup.mode === 'full' || setup.approved !== null;
  const declined = setup.approved === false;
  return (
    <>
      <div className="hl-modes">
        {MODES.map((m) => (
          <div key={m.key} data-on={m.key === setup.mode}>
            <Icon name={m.icon} size={20} />
            <span className="nv-two">
              <b>{m.label}</b>
              <span>{m.line}</span>
            </span>
            {m.key === setup.mode && <Icon name="check" size={18} />}
          </div>
        ))}
      </div>
      {done && (
        <article className="nv-receipt hl-in">
          <h4>Deploy the pricing page</h4>
          <dl>
            <dt>Steps run</dt>
            <dd>{declined ? '14 of 15' : '15'}</dd>
            <dt>Skipped</dt>
            <dd>{declined ? 'The deploy' : 'Phone check'}</dd>
            <dt>Time</dt>
            <dd>4 min</dd>
            <dt>Ran on</dt>
            <dd>{setup.plans.length ? planName(setup.plans[0]) : 'Your plan'}</dd>
            <dt>{setup.mode === 'full' ? 'Allowed by' : declined ? 'Declined by' : 'OK’d by'}</dt>
            <dd>{setup.mode === 'full' ? 'Full access' : 'You'}</dd>
          </dl>
          <div className="nv-receipt-foot">
            <span className="hl-who">
              <Face who={who} size={20} />
              {pilot(who).name}
            </span>
            <span className="mark">{declined ? 'Declined' : setup.mode === 'full' ? 'Done' : 'OK’d'}</span>
          </div>
        </article>
      )}
    </>
  );
}

const STATIONS = ['Plan', 'Build', 'Checks', 'Review', 'Shipped'] as const;
const WORK = ['Refund form fix', 'Launch email', 'Onboarding copy', 'Invoice wording'];
const DOING = ['Planning', 'Working on it', 'Checking it', 'Waits for you'];

/** The board: every hire has a ticket, and the tickets move on their own. */
function Board({ hires }: { hires: PilotKey[] }) {
  const reduced = useReducedMotion();
  const crew: PilotKey[] = hires.length ? hires : ['nova'];
  const [tick, setTick] = useState(0);
  useEffect(() => {
    if (reduced) return;
    const id = window.setInterval(() => setTick((n) => n + 1), 2600);
    return () => clearInterval(id);
  }, [reduced]);
  const tickets = WORK.slice(0, Math.max(2, Math.min(4, crew.length + 1))).map((title, i) => ({ title, who: crew[i % crew.length], at: (i + tick) % 4 }));
  return (
    <div className="hl-board">
      {STATIONS.map((name, s) => (
        <section key={name}>
          <h4>{name}</h4>
          {s < 4 ? (
            tickets
              .filter((t) => t.at === s)
              .map((t) => (
                <div className="nv-ticket hl-in" key={t.title}>
                  <b>{t.title}</b>
                  <span className="nv-ticket-who">
                    <Face who={t.who} size={20} live mood={s === 3 ? 'idle' : 'thinking'} />
                    {pilot(t.who).name}
                    <span className={s === 3 ? undefined : 'shimmer'}>{DOING[s]}</span>
                  </span>
                  {s === 3 && (
                    <span className="mark">
                      <Icon name="hand" size={16} />
                      Needs your OK
                    </span>
                  )}
                </div>
              ))
          ) : (
            <p className="hl-shipped">
              <Face who={crew[0]} size={20} />
              Pricing page
              <span>{crew.length ? pilot(crew[0]).name : 'Nova'}, just now</span>
            </p>
          )}
        </section>
      ))}
    </div>
  );
}

export function Thing({ which, setup }: { which: ThingKey; setup: Setup }) {
  const hires = setup.jobs.map((j) => job(j).pilot);
  switch (which) {
    case 'models':
      return <Models setup={setup} />;
    case 'room':
      return <Room setup={setup} />;
    case 'badges':
      return <Badges setup={setup} hires={hires} />;
    case 'brain':
      return <BrainThing setup={setup} />;
    case 'rules':
      return <Rules setup={setup} hires={hires} />;
    case 'board':
      return <Board hires={hires} />;
  }
}
