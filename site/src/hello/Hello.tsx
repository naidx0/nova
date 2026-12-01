import { useCallback, useEffect, useLayoutEffect, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import './hello.css';
import { Icon } from '@/brand/Icon';
import { LiveWordmark } from '@/brand/Wordmark';
import { pilot, type PilotKey } from '@/brand/pilots';
import { useReducedMotion } from '@/brand/motion';
import { Brand, CodeRow, Eyes, Face, Mention, Person, PilotRow, Row, WorkingLine } from '@/app/kit';
import { usePageMode } from '@/app/mode';
import { Plate } from '@/sky/Plate';
import { TOOLS } from '@/landing/works-with';
import { EMPTY, JOBS, MODES, OFFERS, SOURCES, job, list, mode, planName, readAfter, readDecision, readJobs, readMode, readOwnTool, readPlans, readSources, readTeam, source, type Setup, type StepKey } from './script';
import { TEAMMATES, THING_NAME, Thing, type ThingKey } from './Things';
import { Composer, Room, ThreadPane, emptyStore, viewKey, type View } from './Rooms';

/**
 * The top of the front page: the sky, Nova, and one question already asked. The first answer opens the
 * app in a window that floats over the sky, and each answer after it builds a part of the company: the
 * sidebar fills, and the thing an answer set up opens beside the chat. When the setup is done every
 * row in the window opens, and the thread can be worked through. Left alone, Nova walks through it by
 * itself. Nothing leaves the page.
 */
type Item =
  | { id: number; from: 'you'; text: string }
  | { id: number; from: 'nova'; kind: 'say'; node: ReactNode }
  | { id: number; from: 'nova'; kind: 'run' }
  | { id: number; from: 'nova'; kind: 'ask' }
  | { id: number; from: 'nova'; kind: 'thing'; thing: ThingKey }
  | { id: number; from: 'nova'; kind: 'summary' };
type Draft = Item extends infer I ? (I extends { id: number } ? Omit<I, 'id'> : never) : never;
type PaneKey = ThingKey | 'thread';
/** Where the talk stood before an answer, so one step can be taken back. */
interface Snap {
  phase: 'arrival' | 'app';
  step: StepKey;
  setup: Setup;
  feed: Item[];
  pane: PaneKey | null;
}

const CANCELLED = Symbol('cancelled');
const QUESTIONS: Partial<Record<StepKey, string>> = {
  plans: 'Which AI plans do you already pay for? One, or a few.',
  team: 'Is it just you, or a team?',
  jobs: 'What should come off your plate first?',
  brain: 'Where does what you know live today?',
  rules: 'Last one. How much may Pilots do without asking you?',
};
/** The tile for a tool that is not on the list. */
const OWN = 'own';

export function Hello() {
  const [pageMode, flip] = usePageMode();
  const reduced = useReducedMotion();
  const [phase, setPhase] = useState<'arrival' | 'app'>('arrival');
  const [step, setStep] = useState<StepKey>('plans');
  const [setup, setSetupState] = useState<Setup>(EMPTY);
  const [feed, setFeed] = useState<Item[]>([]);
  const [typing, setTyping] = useState(false);
  const [busy, setBusy] = useState(false);
  const [draft, setDraft] = useState('');
  const [picked, setPicked] = useState<string[]>([]);
  const [pane, setPane] = useState<PaneKey | null>(null);
  /** On a narrow window the pane opens over the talk, and only when it is asked for. */
  const [sheet, setSheet] = useState(false);
  const [runLive, setRunLive] = useState(false);
  const [view, setView] = useState<View>({ kind: 'nova' });
  /** A friend the visitor added, when they work alone. */
  const [friend, setFriend] = useState(false);
  const [past, setPast] = useState<Snap[]>([]);
  /** True once the visitor has typed or pressed anything: from then on Nova waits for them. */
  const [engaged, setEngaged] = useState(false);
  const [showing, setShowing] = useState(false);

  const seq = useRef(0);
  const token = useRef(0);
  const live = useRef(setup);
  const rooms = useRef(emptyStore());
  const root = useRef<HTMLElement>(null);
  const input = useRef<HTMLInputElement>(null);
  const scroller = useRef<HTMLDivElement>(null);
  const setSetup = (next: Setup) => {
    live.current = next;
    setSetupState(next);
  };

  const push = useCallback((item: Draft) => setFeed((f) => [...f, { ...item, id: ++seq.current } as Item]), []);
  const wait = useCallback((ms: number, my: number) => new Promise<void>((ok, no) => window.setTimeout(() => (token.current === my ? ok() : no(CANCELLED)), reduced ? 0 : ms)), [reduced]);
  /** Nova thinks (the eyes blink), then says each line as its own bubble. */
  const say = useCallback(
    async (my: number, ...lines: ReactNode[]) => {
      for (const node of lines) {
        setTyping(true);
        await wait(760, my);
        setTyping(false);
        push({ from: 'nova', kind: 'say', node });
        await wait(280, my);
      }
    },
    [push, wait],
  );
  const open = (thing: ThingKey) => {
    setPane(thing);
    setSheet(false);
    push({ from: 'nova', kind: 'thing', thing });
  };
  /** Opens a thing beside the chat because the visitor pressed for it. */
  const show = (k: PaneKey) => {
    setPane(k);
    setSheet(true);
  };
  const next = async (my: number, to: StepKey) => {
    const q = QUESTIONS[to];
    if (q) await say(my, q);
    setPicked([]);
    setStep(to);
  };
  /** Remembers where things stand, so Back has somewhere to go. */
  const remember = () => setPast((p) => [...p, { phase, step, setup: live.current, feed, pane }]);

  /** One answer in, the next part of the company out. */
  const answer = async (text: string) => {
    if (busy || !text.trim()) return;
    const my = token.current;
    const s = live.current;
    setDraft('');
    setShowing(false);
    setBusy(true);
    try {
      if (step !== 'done') remember();
      if (phase === 'arrival') {
        // The window opens with what was said on the sky already in it.
        setPhase('app');
        push({ from: 'nova', kind: 'say', node: `${hello()}. I’m Nova, your first Pilot.` });
        push({ from: 'nova', kind: 'say', node: QUESTIONS.plans });
        await wait(560, my);
      }
      push({ from: 'you', text: text.trim() });
      await wait(240, my);
      if (step === 'plans') {
        const own = readOwnTool(text);
        const plans = readPlans(text) ?? (own ? [] : null);
        if (!plans) return void (await say(my, 'I didn’t catch a plan in that. Tap one, or name it: Claude Code, Codex, Cursor.'));
        setSetup({ ...s, plans, ownTool: own, plansAsked: true });
        open('models');
        await say(
          my,
          plans.length === 0
            ? own
              ? 'Noted. I need one of these to run today, and I pick up new tools as they come out.'
              : 'That’s fine. I need one to run, so add it when you have it.'
            : plans.length === 1
              ? `Good. I’ll run on your ${planName(plans[0])} plan, signed in by you on your own computer. No second bill for the models.`
              : 'Good. Any Pilot can run on any of them, and you choose which plan a run uses. No second bill for the models.',
          ...(own && plans.length ? ['And I pick up new tools as they come out.'] : []),
        );
        await next(my, 'team');
      } else if (step === 'team') {
        const t = readTeam(text);
        if (!t) return void (await say(my, 'Just you, or are there others? Either is fine.'));
        setSetup({ ...s, ...t });
        open('room');
        await say(my, t.team === 'solo' ? 'Then it’s you and your Pilots. You can still add a friend any time: their Pilots talk to yours, and nothing moves when they join.' : 'A team, then. People and Pilots talk in the same threads, and an approval goes to whoever owns the work.');
        await next(my, 'jobs');
      } else if (step === 'jobs') {
        const jobs = readJobs(text);
        if (!jobs) return void (await say(my, 'Name a kind of work: code, research, your inbox, design, writing.'));
        setSetup({ ...s, jobs });
        open('badges');
        const hires = jobs.map((j) => job(j).pilot);
        await say(
          my,
          <>
            Hired.{' '}
            {hires.slice(0, 3).map((h) => (
              <span key={h}>
                <Mention who={h} /> {pilot(h).does.replace(/\.$/, '').replace(/^./, (c) => c.toLowerCase())}.{' '}
              </span>
            ))}
          </>,
          'Each carries a badge: its job, the plan it runs on, and how much it may do alone.',
        );
        await next(my, 'brain');
      } else if (step === 'brain') {
        const b = readSources(text);
        if (!b) return void (await say(my, 'Name a place: Slack, Gmail, Notion, your meetings, your old chats. Or say “in my head”.'));
        setSetup({ ...s, sources: b.sources, otherMemory: b.other, brainAsked: true });
        open('brain');
        await say(
          my,
          b.sources.length || b.other ? 'Importing. It lands in one file on your disk, and the search runs on your computer. Every answer says where it came from.' : 'Then we start one. I keep what you decide as you work, in one file on your disk.',
          s.team === 'team' ? 'A teammate’s Pilot can ask me things. I decide what to share. Nobody reads your memory directly.' : 'If a friend’s Pilot asks me something, I decide what to share. Nobody reads your memory directly.',
        );
        await next(my, 'rules');
      } else if (step === 'rules') {
        const m = readMode(text);
        if (!m) return void (await say(my, 'Three ways: full access, auto, or accept edits.'));
        setSetup({ ...s, mode: m, approved: null });
        open('rules');
        const who = s.jobs.length ? job(s.jobs[0]).pilot : 'nova';
        await say(
          my,
          <>
            {mode(m).label}. Watch one run: <Mention who={who} /> deploys the pricing page.
          </>,
        );
        setRunLive(true);
        push({ from: 'nova', kind: 'run' });
        await wait(2400, my);
        setRunLive(false);
        if (m === 'full') {
          setSetup({ ...live.current, approved: true });
          await say(my, 'It ran all 15 steps and told you after. The receipt is beside us.');
          await wait(2400, my);
          await finish(my);
        } else {
          await say(my, m === 'auto' ? 'I let 14 steps through and stopped at one.' : 'The edits went through. One command waits for you.');
          push({ from: 'nova', kind: 'ask' });
          setStep('run');
        }
      } else if (step === 'run') {
        const ok = readDecision(text);
        if (ok === null) return void (await say(my, 'Approve it, or decline it.'));
        await decide(ok, my);
      } else {
        const about = readAfter(text);
        if (about === 'again') return restart();
        await say(
          my,
          about === 'get'
            ? 'Nova is still being built, one native app for your computer. The install page says where each build stands.'
            : about === 'pilot'
              ? 'A Pilot is an AI teammate with one job, a badge, and a person it answers to.'
              : about === 'private'
                ? 'Pilots run on your computer through your own sign-ins. What travels between your devices is sealed before it leaves.'
                : about === 'team'
                  ? 'Invite people with a code. Their Pilots can talk to yours, and each of you keeps your own memory.'
                  : 'On this page I only know the setup. Ask me again inside Nova.',
        );
      }
    } catch (e) {
      if (e !== CANCELLED) throw e;
    } finally {
      if (token.current === my) setBusy(false);
    }
  };

  const decide = async (ok: boolean, my: number) => {
    setSetup({ ...live.current, approved: ok });
    await say(my, ok ? 'Deployed. The receipt is beside us: what ran, what was skipped, and who said OK.' : 'Left as it was. The receipt says that too.');
    await wait(2400, my);
    await finish(my);
  };
  /** The setup ends on the receipt, and then the first hire is opened so the visitor can talk to it. */
  const finish = async (my: number) => {
    await wait(900, my);
    await say(my, 'That’s your company. It took one conversation.');
    push({ from: 'nova', kind: 'summary' });
    setPane('board');
    setStep('done');
    const first = live.current.jobs.length ? job(live.current.jobs[0]).pilot : null;
    if (!first) return;
    await wait(1800, my);
    await say(
      my,
      <>
        <Mention who={first} /> is ready. I’m opening it for you. Every row on the left opens too.
      </>,
    );
    await wait(1500, my);
    setView({ kind: 'pilot', who: first });
    setPane('badges');
  };
  /** A press on Approve or Decline: the same as typing it. */
  const press = async (ok: boolean) => {
    if (busy || step !== 'run') return;
    setEngaged(true);
    const my = token.current;
    setBusy(true);
    try {
      remember();
      push({ from: 'you', text: ok ? 'Approve' : 'Decline' });
      await decide(ok, my);
    } catch (e) {
      if (e !== CANCELLED) throw e;
    } finally {
      if (token.current === my) setBusy(false);
    }
  };

  /** Stops whatever Nova is in the middle of saying. */
  const hush = () => {
    token.current += 1;
    setTyping(false);
    setRunLive(false);
    setBusy(false);
    setShowing(false);
    setDraft('');
    setPicked([]);
    setView({ kind: 'nova' });
  };
  const restart = () => {
    hush();
    setEngaged(true);
    setSetup(EMPTY);
    setFeed([]);
    setPane(null);
    setPast([]);
    setFriend(false);
    rooms.current = emptyStore();
    setStep('plans');
    setPhase('arrival');
  };
  /** One step back: the talk, the sidebar and the pane as they were before the last answer. */
  const back = () => {
    const snap = past[past.length - 1];
    if (!snap) return;
    hush();
    setEngaged(true);
    setPast(past.slice(0, -1));
    setSetup(snap.setup);
    setFeed(snap.feed);
    setPane(snap.pane);
    setStep(snap.step);
    setPhase(snap.phase);
  };
  // The mark in the page's top bar starts the setup over.
  useEffect(() => {
    const again = () => restart();
    window.addEventListener('nova:restart', again);
    return () => window.removeEventListener('nova:restart', again);
  });

  /** What Enter sends when the box is empty: the picked tiles, or the answer Nova offers. */
  const names =
    step === 'plans'
      ? picked.map((k) => (k === OWN ? 'another one' : TOOLS.find((t) => t.key === k)!.name))
      : step === 'jobs'
        ? picked.map((k) => JOBS.find((j) => j.key === k)!.label)
        : step === 'brain'
          ? picked.map((k) => SOURCES.find((x) => x.key === k)!.name)
          : [];
  const offer = names.length ? list(names) : OFFERS[step];
  const send = () => answer(draft.trim() || offer);
  const toggle = (key: string) => {
    setEngaged(true);
    setPicked((p) => (p.includes(key) ? p.filter((k) => k !== key) : [...p, key]));
    input.current?.focus({ preventScroll: true });
  };
  const choose = (text: string) => {
    setEngaged(true);
    void answer(text);
  };
  /** True while the top of the page is what the visitor is looking at. */
  const inSight = () => (root.current?.getBoundingClientRect().bottom ?? 0) > window.innerHeight * 0.55;

  // Left alone, Nova answers for the visitor: it types the offered answer into the box, then sends it.
  useEffect(() => {
    if (engaged || busy || reduced || step === 'done' || view.kind !== 'nova') return;
    const text = OFFERS[step];
    let n = 0;
    let timer = window.setTimeout(
      function type() {
        if (!inSight()) return void (timer = window.setTimeout(type, 2000));
        setShowing(true);
        n += 1;
        setDraft(text.slice(0, n));
        timer = window.setTimeout(n < text.length ? type : () => void answer(text), n < text.length ? 46 : 720);
      },
      phase === 'arrival' ? 6000 : step === 'run' ? 3200 : 3600,
    );
    return () => clearTimeout(timer);
    // The answer function is read fresh each time this runs; it is not a dependency.
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [engaged, busy, reduced, step, view.kind]);
  const takeOver = () => {
    if (engaged) return;
    setEngaged(true);
    if (showing) setDraft('');
    setShowing(false);
  };

  // Enter sends from anywhere at the top of the page, so the whole setup can be walked with one key.
  useEffect(() => {
    const key = (e: KeyboardEvent) => {
      if (view.kind !== 'nova') return;
      if (e.key.length === 1 && !e.metaKey && !e.ctrlKey && !e.altKey && !e.isComposing) {
        // A letter typed with nothing clicked goes into Nova's box while the top of the page is in sight.
        // A space with nothing written still scrolls the page.
        const box = input.current;
        if (!box) return;
        const idle = e.key === ' ' && (showing || !draft);
        if (e.target === document.body && inSight() && !idle) box.focus({ preventScroll: true });
        // The first letter replaces the answer Nova was typing for the visitor.
        if (showing && document.activeElement === box) box.value = '';
        return;
      }
      if (e.key !== 'Enter' || e.target instanceof HTMLButtonElement || e.target instanceof HTMLAnchorElement) return;
      // In Nova's own box Enter always sends. With nothing focused it sends while the top of the page is in sight.
      const inside = e.target instanceof Node && root.current?.contains(e.target);
      if (!inside && !(e.target === document.body && inSight())) return;
      e.preventDefault();
      takeOver();
      void answer((showing ? '' : draft.trim()) || offer);
    };
    document.addEventListener('keydown', key);
    return () => document.removeEventListener('keydown', key);
  });

  useLayoutEffect(() => {
    const el = scroller.current;
    if (el) el.scrollTo({ top: el.scrollHeight, behavior: reduced ? 'instant' : 'smooth' });
  }, [feed.length, typing, step, reduced, view.kind]);
  useEffect(() => {
    if (phase === 'app' && view.kind === 'nova' && inSight() && window.matchMedia('(hover: hover)').matches) input.current?.focus({ preventScroll: true });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [phase, step, view.kind]);

  const hires = setup.jobs.map((j) => job(j).pilot);
  const worker: PilotKey = hires[0] ?? 'nova';
  const waiting = step === 'run';
  const shipped = setup.approved === true;
  const done = step === 'done';
  const at = viewKey(view);
  const go = (v: View) => {
    setEngaged(true);
    setView(v);
    if (v.kind === 'thread') setPane('thread');
  };
  const people = setup.team === 'team' ? TEAMMATES : friend ? TEAMMATES.slice(0, 1) : [];

  return (
    <section id="top" ref={root} className="hl nv" data-phase={phase} data-pane={pane ? 'open' : 'empty'} data-sheet={sheet} data-showing={showing} data-step={step} data-busy={busy} data-view={at} aria-labelledby="hello-h">
      <div className="hl-sky" aria-hidden="true">
        <Plate live layers="sky" />
      </div>

      <div className="hl-arrival" aria-hidden={phase !== 'arrival'} inert={phase !== 'arrival'}>
        <h1 id="hello-h" className="t-display">
          {hello()}. I’m <LiveWordmark ground={pageMode === 'dark' ? 'night' : 'sky'} className="hl-name" />.
        </h1>
        <p className="hl-arrival-lead">I’ll set up your company while we talk.</p>
        <p className="hl-arrival-q">Which AI plans do you already pay for?</p>
        {phase === 'arrival' && (
          <>
            <Composer inputRef={input} draft={draft} onDraft={(v) => (takeOver(), setDraft(v))} offer={offer} onSend={() => (takeOver(), send())} busy={busy} big />
            <Options step="plans" picked={picked} onToggle={toggle} onChoose={choose} />
          </>
        )}
      </div>

      <div className="hl-win" aria-hidden={phase !== 'app'} inert={phase !== 'app'}>
        <aside className="nv-side hl-side" aria-label="Your workspace, so far">
          <div className="nv-side-top">
            <button type="button" className="nv-ws hl-again" onClick={restart} title="Start over">
              <img src="/brand/nova-eyes.svg" alt="" width={20} height={20} />
              Your company
            </button>
            <button type="button" className="nv-tool" onClick={restart} aria-label="Start over">
              <Icon name="refresh" size={16} />
            </button>
          </div>
          {done && (
            <div className="nv-sec hl-in">
              <Row icon="mission-control" on={pane === 'board'} onClick={() => show('board')}>
                Mission Control
              </Row>
            </div>
          )}
          <div className="nv-sec">
            <p className="nv-sec-name">Pilots</p>
            <PilotRow who="nova" last={done ? 'Your company is set up' : 'Setting up your company'} on={at === 'nova'} live mood={typing ? 'thinking' : 'idle'} onClick={() => go({ kind: 'nova' })} />
            {hires.map((h, i) => (
              <div className="hl-in" key={h} style={{ animationDelay: `${i * 140}ms` }}>
                <PilotRow
                  who={h}
                  last={i === 0 && waiting ? 'Needs your OK' : i === 0 && runLive ? 'Deploying the pricing page' : i === 0 && shipped ? 'Shipped the pricing page' : 'Ready when you are'}
                  wait={i === 0 && waiting}
                  mood={i === 0 && runLive ? 'thinking' : 'idle'}
                  on={at === `pilot ${h}`}
                  live
                  onClick={() => (done ? go({ kind: 'pilot', who: h }) : show('badges'))}
                />
              </div>
            ))}
          </div>
          {setup.team === 'team' && (
            <div className="nv-sec hl-in">
              <p className="nv-sec-name">Channels</p>
              {(['general', 'launch'] as const).map((name) => (
                <Row key={name} icon="hashtag" on={at === `channel ${name}`} onClick={done ? () => go({ kind: 'channel', name }) : undefined}>
                  {name}
                </Row>
              ))}
            </div>
          )}
          {setup.mode && (
            <div className="nv-sec hl-in">
              <p className="nv-sec-name">Threads</p>
              <button type="button" className="hl-plain" data-on={at === 'thread'} onClick={() => (done ? go({ kind: 'thread' }) : show('thread'))} aria-label="Open the thread: Deploy the pricing page">
                <CodeRow title="Deploy the pricing page" branch="feat/pricing" counts="+5 -2" wait={waiting && !hires.length} />
              </button>
            </div>
          )}
          {setup.team && (
            <div className="nv-sec hl-in">
              <p className="nv-sec-name">People</p>
              <div className="nv-row">
                <Person name="You" hex="#7cc4ff" size={18} />
                <span>You</span>
              </div>
              {people.map((p) =>
                done ? (
                  <button type="button" className="nv-row hl-in" key={p.name} data-on={at === `person ${p.name}`} onClick={() => go({ kind: 'person', name: p.name })}>
                    <Person name={p.name} hex={p.hex} size={18} />
                    <span>{p.name}</span>
                  </button>
                ) : (
                  <div className="nv-row hl-in" key={p.name}>
                    <Person name={p.name} hex={p.hex} size={18} />
                    <span>{p.name}</span>
                  </div>
                ),
              )}
              {setup.team === 'solo' && !friend && done && (
                <button
                  type="button"
                  className="nv-row hl-in hl-add-friend"
                  onClick={() => {
                    setFriend(true);
                    go({ kind: 'person', name: 'Dana' });
                  }}
                >
                  <Icon name="plus" size={18} />
                  <span>Add a friend</span>
                </button>
              )}
            </div>
          )}
          <button type="button" className="nv-tool hl-mode" onClick={flip} aria-label={pageMode === 'dark' ? 'Switch to light' : 'Switch to dark'}>
            <Icon name={pageMode === 'dark' ? 'sun' : 'moon'} size={18} />
          </button>
        </aside>

        <div className="hl-main">
          <header className="nv-top">
            <span className="hl-top-left">
              {view.kind !== 'nova' ? (
                <button type="button" className="nv-tool hl-back" onClick={() => go({ kind: 'nova' })} aria-label="Back to Nova" title="Back to Nova">
                  <Icon name="undo" size={18} />
                </button>
              ) : (
                past.length > 0 && (
                  <button type="button" className="nv-tool hl-back" onClick={back} aria-label="Back one step" title="Back one step">
                    <Icon name="undo" size={18} />
                  </button>
                )
              )}
            </span>
            <span className="nv-room" key={at}>
              {view.kind === 'nova' ? (
                <Face who="nova" size={24} live mood={typing ? 'thinking' : 'idle'} />
              ) : view.kind === 'pilot' ? (
                <Face who={view.who} size={24} live />
              ) : view.kind === 'channel' ? (
                <Icon name="hashtag" size={18} />
              ) : view.kind === 'thread' ? (
                <Icon name="laptop" size={18} />
              ) : (
                <Person name={view.name} hex={TEAMMATES.find((t) => t.name === view.name)?.hex ?? '#7cc4ff'} size={22} />
              )}
              {view.kind === 'nova' ? 'Nova' : view.kind === 'pilot' ? pilot(view.who).name : view.kind === 'thread' ? 'Deploy the pricing page' : view.name}
            </span>
            <span className="nv-top-right" />
          </header>

          {view.kind !== 'nova' ? (
            <Room key={at} view={view} setup={setup} store={rooms.current} onThread={() => go({ kind: 'thread' })} />
          ) : (
            <>
              <div className="hl-scroll" ref={scroller}>
                <div className="hl-feed" role="log" aria-live="polite">
                  {turns(feed).map((turn) => (
                    <div className="nv-turn" data-from={turn[0].from === 'you' ? 'you' : 'pilot'} key={turn[0].id}>
                      {turn.map((it) =>
                        it.from === 'you' ? (
                          <p className="nv-bub hl-in" key={it.id}>
                            {it.text}
                          </p>
                        ) : it.kind === 'say' ? (
                          <p className="nv-bub hl-in" key={it.id}>
                            {it.node}
                          </p>
                        ) : it.kind === 'run' ? (
                          <WorkingLine live={runLive} key={it.id}>
                            {runLive ? `${pilot(worker).name} is deploying the pricing page` : 'Worked for 4 min'}
                          </WorkingLine>
                        ) : it.kind === 'ask' ? (
                          setup.approved === null ? (
                            <div className="nv-approval hl-in" key={it.id}>
                              <p className="nv-ask">
                                <Icon name="hand" size={18} />
                                {setup.mode === 'edits' ? 'Run the deploy command?' : 'Deploy the pricing page to production?'}
                              </p>
                              <div className="nv-decide">
                                <button type="button" className="btn btn-fill btn-decides" onClick={() => press(true)}>
                                  Approve
                                </button>
                                <button type="button" className="btn btn-line btn-decides" onClick={() => press(false)}>
                                  Decline
                                </button>
                              </div>
                            </div>
                          ) : (
                            <span className="mark hl-in" key={it.id} tabIndex={0}>
                              {setup.approved ? 'OK’d' : 'Declined'}
                              <span className="mark-who">{setup.approved ? 'OK’d by you, just now' : 'Declined by you, just now'}</span>
                            </span>
                          )
                        ) : it.kind === 'thing' ? (
                          <div className="hl-inline hl-in" key={it.id}>
                            <p className="t-label">{THING_NAME[it.thing]}</p>
                            <Thing which={it.thing} setup={setup} />
                          </div>
                        ) : (
                          <Summary key={it.id} setup={setup} onAgain={restart} />
                        ),
                      )}
                    </div>
                  ))}
                  {typing && (
                    <div className="nv-turn" data-from="pilot">
                      <p className="nv-bub">
                        <Eyes />
                      </p>
                    </div>
                  )}
                </div>
              </div>

              <footer className="hl-foot">
                {!busy && !done && step !== 'run' && phase === 'app' && <Options step={step} picked={picked} onToggle={toggle} onChoose={choose} />}
                {phase === 'app' && <Composer inputRef={input} draft={draft} onDraft={(v) => (takeOver(), setDraft(v))} offer={done ? 'Ask me something' : offer} onSend={() => (takeOver(), send())} busy={busy} />}
              </footer>
            </>
          )}
        </div>

        <aside className="hl-pane" aria-label="Beside the chat">
          {pane ? (
            <div className="hl-pane-in" key={pane}>
              <p className="t-label">
                {pane === 'thread' ? 'Thread' : THING_NAME[pane]}
                <button type="button" className="nv-tool hl-pane-x" onClick={() => setSheet(false)} aria-label="Close">
                  <Icon name="x" size={16} />
                </button>
              </p>
              {pane === 'thread' ? <ThreadPane setup={setup} /> : <Thing which={pane} setup={setup} />}
            </div>
          ) : (
            <div className="hl-pane-empty">
              <Plate layers="sky" />
              <p>Your company builds here as we talk.</p>
            </div>
          )}
        </aside>
      </div>
    </section>
  );
}

/** Messages in a row from one side read as one turn. */
function turns(feed: Item[]): Item[][] {
  const out: Item[][] = [];
  for (const it of feed) {
    const last = out[out.length - 1];
    if (last && last[0].from === it.from) last.push(it);
    else out.push([it]);
  }
  return out;
}

const MODE_ICON = Object.fromEntries(MODES.map((m) => [m.label, m.icon])) as Record<string, (typeof MODES)[number]['icon']>;

/** What can be tapped instead of typed. Tiles that add up (plans, work, places) and pills that decide. */
function Options({ step, picked, onToggle, onChoose }: { step: StepKey; picked: string[]; onToggle: (k: string) => void; onChoose: (text: string) => void }) {
  if (step === 'plans')
    return (
      <ul className="hl-tiles hl-in" aria-label="Plans you can pick">
        {TOOLS.map((t) => (
          <li key={t.key}>
            <button type="button" aria-pressed={picked.includes(t.key)} onClick={() => onToggle(t.key)}>
              <Brand src={t.logo} size={24} />
              {t.name}
              <i className="hl-tick" aria-hidden="true" />
            </button>
          </li>
        ))}
        <li>
          <button type="button" aria-pressed={picked.includes(OWN)} onClick={() => onToggle(OWN)}>
            <Icon name="plus" size={20} />
            Another one
            <i className="hl-tick" aria-hidden="true" />
          </button>
        </li>
      </ul>
    );
  if (step === 'jobs')
    return (
      <ul className="hl-tiles hl-in" aria-label="Work you can hand over">
        {JOBS.map((j) => (
          <li key={j.key}>
            <button type="button" aria-pressed={picked.includes(j.key)} onClick={() => onToggle(j.key)}>
              <Face who={j.pilot} size={24} />
              {j.label}
              <i className="hl-tick" aria-hidden="true" />
            </button>
          </li>
        ))}
      </ul>
    );
  if (step === 'brain')
    return (
      <ul className="hl-tiles hl-in" aria-label="Places Nova can import from">
        {SOURCES.map((s) => (
          <li key={s.key}>
            <button type="button" aria-pressed={picked.includes(s.key)} onClick={() => onToggle(s.key)}>
              <Brand src={s.logo} size={24} />
              {s.name}
              <i className="hl-tick" aria-hidden="true" />
            </button>
          </li>
        ))}
      </ul>
    );
  const pills = step === 'team' ? ['Just me', 'A team'] : step === 'rules' ? MODES.map((m) => m.label) : [];
  return (
    <ul className="hl-tiles hl-pick hl-in">
      {pills.map((p) => (
        <li key={p}>
          <button type="button" onClick={() => onChoose(p)}>
            {step === 'team' ? <Icon name={p === 'Just me' ? 'user-check' : 'users'} size={20} /> : <Icon name={MODE_ICON[p]} size={20} />}
            {p}
          </button>
        </li>
      ))}
    </ul>
  );
}

/** Nova greets by the visitor's own clock. */
function hello(): string {
  const h = new Date().getHours();
  return h < 5 ? 'Evening' : h < 12 ? 'Morning' : h < 18 ? 'Afternoon' : 'Evening';
}

/** The company the talk made, on one receipt. */
function Summary({ setup, onAgain }: { setup: Setup; onAgain: () => void }) {
  const hires = setup.jobs.map((j) => job(j).pilot);
  const brain = [...setup.sources.map((k) => source(k).name), ...(setup.otherMemory ? [setup.otherMemory.replace(/^./, (c) => c.toUpperCase())] : [])];
  return (
    <article className="nv-receipt hl-summary hl-in">
      <h4>Your company</h4>
      <dl>
        <dt>Runs on</dt>
        <dd>{setup.plans.length ? list(setup.plans.map(planName)) : 'A plan you add later'}</dd>
        <dt>People</dt>
        <dd>{setup.team === 'team' ? `You and ${Math.max(1, setup.size - 1)} more` : 'You'}</dd>
        <dt>Pilots</dt>
        <dd className="hl-faces" style={{ '--n': hires.length + 1 } as CSSProperties}>
          <Face who="nova" size={20} />
          {hires.map((h) => (
            <Face key={h} who={h} size={20} />
          ))}
        </dd>
        <dt>Brain</dt>
        <dd>{brain.length ? list(brain) : 'Starts today'}</dd>
        <dt>Pilots may</dt>
        <dd>{setup.mode ? mode(setup.mode).label : 'Ask first'}</dd>
      </dl>
      <div className="nv-receipt-foot">
        <a className="btn btn-fill btn-decides" href="/install">
          Get Nova
        </a>
        <button type="button" className="btn btn-grey" onClick={onAgain}>
          Start over
        </button>
      </div>
    </article>
  );
}
