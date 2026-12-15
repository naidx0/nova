import { useEffect, type ReactNode } from 'react';
import { ArrowUp, ArrowUpRight, Check, Cursor, FileText, GitBranch, Hash, MagnifyingGlass, NotePencil, Plus, SidebarSimple } from '@phosphor-icons/react';
import { Kite } from './Kite';
import { useScene } from './motion';
import { Term } from './Term';
import { PilotFace } from './PilotFace';

function Composer({ channel, attached }: { channel?: string; attached?: boolean }) {
  return (
    <div className="composer">
      <Plus />
      <span>{attached ? <span className="dropped"><FileText />landing.md</span> :
        channel ? 'Message ' + channel : 'Send a follow-up…'}</span>
      {channel && <a href="#brief" title="Start a coding thread">
        <NotePencil />Task{channel === 'Atlas' && <Cursor className="task-pointer" weight="fill" aria-hidden="true" />}
      </a>}
      {!channel && <small>GPT-6.3 Astra <span>High</span></small>}
      <ArrowUp />
    </div>
  );
}

// Sample portrait by Michael Dam on Unsplash (photo mEZ3PoFGs_k).
function Maya() {
  return <img className="maya" src="/desktop/maya.jpg" width="24" height="24" alt="" />;
}

function Conversation({ children, direct = false, attached }: { children: ReactNode; direct?: boolean; attached?: boolean }) {
  return (
    <div className="window conversation">
      <div className="window-bar">
        <SidebarSimple />{direct ? <><PilotFace />Atlas</> : <><Hash />flight-lab</>}
        {!direct && <div className="presence" aria-hidden="true"><Maya /><PilotFace /><PilotFace name="Iris" /></div>}
        <span>Details</span>
      </div>
      {children}
      <Composer channel={direct ? 'Atlas' : '#flight-lab'} attached={attached} />
    </div>
  );
}

type Speaker = 'You' | 'Atlas' | 'Maya Chen' | 'Iris';

function Stream({ text }: { text: string }) {
  return <>{text.split(' ').map((word, i) =>
    <span className="word" key={i} style={{ animationDelay: i * 52 + 'ms' }}>{word} </span>)}</>;
}

function Message({ from, visible = true, stream, children }: { from: Speaker; visible?: boolean; stream?: boolean; children: ReactNode }) {
  return (
    <div className="message" data-speaker={from} data-visible={visible}>
      {from !== 'You' && <div className="sender">{from === 'Maya Chen' ? <Maya /> : <PilotFace name={from} />}{from}</div>}
      <div className="bubble">{stream && typeof children === 'string'
        ? <Stream text={children} />
        : children}</div>
    </div>
  );
}

function Rule() {
  return <mark>Touchdown below 0.2 m/s</mark>;
}

export function Team() {
  const { ref, step, playing } = useScene<HTMLElement>(4, [850, 1300, 1150, 0], 3, .3, true);
  return (
    <section id="workspace" className="chapter">
      <div className="narration">
        <h2>Start in team chat.</h2>
        <p>Make a plan together. Bring in a <Term name="Pilot" /> to record decisions and research open questions while your team keeps talking.</p>
      </div>
      <figure ref={ref} className="studio crop" data-step={step} data-playing={playing}>
        <Conversation>
          <Message from="Maya Chen">Can we train Kite to land on a moving pad?</Message>
          <Message from="You">Yes. What counts as a safe landing?</Message>
          <Message from="Maya Chen"><Rule />. Both skids on the pad.</Message>
          <Message from="You">@Atlas Check the simulator docs and write up our plan.</Message>
          <Message from="Atlas" visible={step >= 1} stream={playing && step === 1}>I’ll check the sensors. @Iris Can you set up the pad?</Message>
          <Message from="Iris" visible={step >= 2} stream={playing && step === 2}>Ready. The pad moves at 2 m/s.</Message>
          <Message from="Atlas" visible={step >= 3}>I’ve got the plan. <a href="#research">Open landing.md</a></Message>
        </Conversation>
      </figure>
    </section>
  );
}

export function Research() {
  const { ref, step, playing } = useScene<HTMLElement>(5, [1300, 1450, 1750, 1200, 0], 4, .32, true);
  useEffect(() => {
    if (!playing || step !== 4) return;
    const file = ref.current?.querySelector('.dropped');
    const origin = ref.current?.querySelector('.research-doc strong');
    if (!file || !origin) return;
    const from = origin.getBoundingClientRect(), to = file.getBoundingClientRect();
    const drop = file.animate([
      { transform: 'translate(' + (from.left - to.left) + 'px,' + (from.top - to.top) + 'px)', opacity: 0 },
      { opacity: 1, offset: .18 },
      { transform: 'translate(0,0)' },
    ], {duration: 640, easing: 'cubic-bezier(.22,.8,.24,1)'});
    return () => drop.cancel();
  }, [ref, playing, step]);
  return (
    <section id="research" className="chapter reverse">
      <div className="narration">
        <h2>Pilots turn research into tasks.</h2>
        <p>Atlas checked the simulator docs through <Term name="MCP" /> and turned Maya’s message into a test plan. Select <strong>Task</strong> to follow that plan into a coding thread.</p>
      </div>
      <figure ref={ref} className="studio crop research" data-step={step} data-playing={playing}>
        <Conversation direct attached={step === 4}>
          <Message from="You">How can we tell a landing from a hover?</Message>
          <div className="lookup">{step === 0 ? <MagnifyingGlass /> : <Check />}
            <span className={step === 0 ? 'shimmer' : ''}>{step === 0 ? 'Searching with Firecrawl…' : 'Firecrawl / Skid contact sensors'}</span>
          </div>
          <div className="lookup" data-visible={step >= 1}>{step === 1 ? <Hash /> : <Check />}
            <span className={step === 1 ? 'shimmer' : ''}>{step === 1 ? 'Reading #flight-lab…' : 'Maya in #flight-lab / Landing speed'}</span>
          </div>
          <Message from="Atlas" stream={playing && step === 1}>
            {step === 0 ? 'I’ll compare the sensor readings for a hover and a landing.' :
              'Check both skids first. A drone can slow down without ever touching the pad.'}
          </Message>
          <div className="research-doc">
            <strong><FileText /><span className={step === 2 ? 'shimmer' : ''}>{step < 2 ? 'Sensor check' : step === 2 ? 'Writing landing.md…' : 'landing.md'}</span></strong>
            <pre aria-label={step < 2 ? 'Hovering above the pad' : 'Both skids touching the pad'}>{step < 2
              ? `     ──┬──      contact  false
       ┆        height   40 cm
   ════════ →   pad      2 m/s`
              : `       ↓        contact  true
     ──┬──      height    0 cm
   ════════ →   pad      2 m/s`}</pre>
            <ul className="checks" data-visible={step >= 2}>
              <li>Both skids touch the pad</li>
              <li><Rule /></li>
              <li>Pad moving at 2 m/s</li>
            </ul>
          </div>
        </Conversation>
        <a href="#brief" className="thread-ticket" data-visible={step === 4}>
          <GitBranch /><span><small>New coding thread</small>Build the landing simulator</span><FileText />landing.md
        </a>
      </figure>
    </section>
  );
}

export function Briefing() {
  const { ref, step, playing, select } = useScene<HTMLElement>(8, [1100, 1200, 1100, 1400, 1300, 1300, 1400, 0], 7, .32, true);
  const reply = 'Kite stopped 40 cm above the pad. The reward keeps climbing even when neither skid touches.';
  return (
    <section id="brief" className="chapter wide">
      <div className="narration">
        <h2>See your code run in the thread.</h2>
        <p>We asked <Term name="Codex" /> to build the drone simulator from Atlas’s plan. In <Term name="Preview" /> we saw Kite earning points without touching the pad.</p>
      </div>
      <figure ref={ref} className="window coding" data-playing={playing} data-step={step}>
        <div className="coding-chat">
          <div className="window-bar"><SidebarSimple />Build the landing simulator</div>
          <Message from="You"><span className="attachment"><FileText />landing.md</span>Build a training environment from this plan. Show me a flight.</Message>
          {[
            ['Reading landing.md…', 'Read landing.md'],
            ['Building the simulator…', 'Built the simulator in 3 files'],
            ['Running flight 42…', 'Replayed flight 42'],
          ].map(([live, done], i) => (
            <div key={live} className="lookup" data-visible={step >= i}>
              {step === i ? <i className="live-dot" /> : <Check />}
              <span className={step === i ? 'shimmer' : ''}>{step === i ? live : done}</span>
            </div>
          ))}
          <div className="reply" data-visible={step >= 3}>{playing && step >= 3 ? <Stream text={reply} /> : reply}</div>
          <a className="review-link" href="#parallax" data-visible={step >= 6}><GitBranch />Review the fix in Parallax <ArrowUpRight /></a>
          <Composer />
          <div className="branch"><GitBranch />kite/flight <span>Codex</span></div>
        </div>
        <div className="preview-pane">
          <Kite step={step} select={select} />
        </div>
      </figure>
    </section>
  );
}

export function Report() {
  const { ref, step, playing } = useScene<HTMLElement>(3, [950, 1250, 0], 2, .3, true);
  return (
    <section id="patch" className="chapter reverse">
      <div className="narration">
        <h2>One multiplayer workspace.</h2>
        <p>Iris ran 100 more flights. Atlas brought the results back to the team channel, where Maya picked the six misses for the next run.</p>
      </div>
      <figure ref={ref} className="studio crop" data-step={step} data-playing={playing}>
        <Conversation>
          <Message from="Atlas">Flight 42 passed. Both skids touched down at <strong>0.16 m/s</strong>.</Message>
          <div className="results-grid">
            <strong>94 of 100 landed</strong>
            <Rule />
            <div className="landings" role="img" aria-label="94 successful landings and six misses">
              {Array.from({ length: 100 }, (_, i) => <i key={i} data-landed={i < 94} />)}
            </div>
            <div><span>94 landed</span><span>6 missed</span></div>
          </div>
          <Message from="Maya Chen" visible={step >= 1}>Save those six for the next training run.</Message>
          <Message from="Iris" visible={step >= 2} stream={playing && step === 2}>I attached the replays to the next task.</Message>
        </Conversation>
      </figure>
    </section>
  );
}
