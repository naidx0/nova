import { type ReactNode } from 'react';
import { ArrowUp, Check, Cursor, FileText, GitBranch, Hash, MagnifyingGlass, NotePencil, Plus, SidebarSimple } from '@phosphor-icons/react';
import { Kite } from './Kite';
import { useScene } from './motion';
import { Term } from './Term';
import { PilotFace } from './PilotFace';

function Composer({ channel }: { channel?: string }) {
  return (
    <div className="composer">
      <Plus />
      <span>{channel ? 'Message ' + channel : 'Send a follow-up…'}</span>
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

function Conversation({ children, direct = false }: { children: ReactNode; direct?: boolean }) {
  return (
    <div className="window conversation">
      <div className="window-bar">
        <SidebarSimple />{direct ? <><PilotFace />Atlas</> : <><Hash />flight-lab</>}
        {!direct && <div className="presence" aria-hidden="true"><Maya /><PilotFace /><PilotFace name="Iris" /></div>}
        <span>Details</span>
      </div>
      {children}
      <Composer channel={direct ? 'Atlas' : '#flight-lab'} />
    </div>
  );
}

type Speaker = 'You' | 'Atlas' | 'Maya Chen' | 'Iris';

function Message({ from, visible = true, stream, children }: { from: Speaker; visible?: boolean; stream?: boolean; children: ReactNode }) {
  return (
    <div className="message" data-speaker={from} data-visible={visible}>
      {from !== 'You' && <div className="sender">{from === 'Maya Chen' ? <Maya /> : <PilotFace name={from} />}{from}</div>}
      <div className="bubble">{stream && typeof children === 'string'
        ? children.split(' ').map((word, i) => <span className="word" key={i} style={{ animationDelay: i * 52 + 'ms' }}>{word} </span>)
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
  const { ref, step, playing } = useScene<HTMLElement>(5, [1450, 1220, 1350, 1100, 0], 4, .32, true);
  return (
    <section id="research" className="chapter reverse">
      <div className="narration">
        <h2>Pilots turn research into tasks.</h2>
        <p>Atlas searched the simulator docs through <Term name="MCP" /> and wrote a test plan around Maya’s rule. We selected <strong>Task</strong> to send the plan to a coding thread.</p>
      </div>
      <figure ref={ref} className="studio crop research" data-step={step} data-playing={playing}>
        <Conversation direct>
          <Message from="You">How can we tell a landing from a hover?</Message>
          <div className="lookup">{step === 0 ? <MagnifyingGlass /> : <Check />}
            <span className={step === 0 ? 'thinking' : ''}>{step === 0 ? 'Searching the simulator docs…' : 'Checked the docs and #flight-lab'}</span></div>
          <Message from="Atlas" stream={playing && step === 1}>
            {step === 0 ? 'I’ll compare the sensor readings for a hover and a landing.' :
              'A hover can look like a landing. Check both skid sensors before measuring vertical speed.'}
          </Message>
          <div className="research-doc">
            <strong><FileText />{step < 2 ? 'Testing Maya’s rule' : 'landing.md'}</strong>
            <Rule />
            <pre aria-label={step < 2 ? 'Hovering above the pad' : 'Both skids touching the pad'}>{step < 2
              ? `     ──┬──      contact  false
       ┆        height   40 cm
   ════════ →   pad      2 m/s`
              : `       ↓        contact  true
     ──┬──      height    0 cm
   ════════ →   pad      2 m/s`}</pre>
            <small>{step < 2 ? 'Hover rejected. No contact.' : 'Count a landing only when both skids touch.'}</small>
          </div>
        </Conversation>
        <a href="#brief" className="thread-ticket" data-visible={step === 4}>
          <GitBranch /><span><small>New coding thread</small>Build the landing simulator</span><FileText />landing.md
        </a>
      </figure>
    </section>
  );
}

export function Briefing({ children }: { children: ReactNode }) {
  const { ref, step, playing } = useScene<HTMLElement>(4, [500, 650, 850, 0], 3, .24, true);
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
          <div className="lookup" data-visible={step >= 1}><Check />Read landing.md</div>
          <div className="lookup" data-visible={step >= 2}><Check />Built the simulator in 3 files</div>
          <div className="lookup" data-visible={step >= 2}><Check /><span className={step === 2 ? 'thinking' : ''}>{step === 2 ? 'Running the simulator…' : 'Replayed flight 42'}</span></div>
          <div className="reply" data-visible={step >= 3}>Kite stopped 40 cm above the pad. I’ll check why the reward keeps climbing.</div>
          <Composer />
          <div className="branch"><GitBranch />kite/flight <span>Codex</span></div>
        </div>
        <div className="preview-pane">
          <Kite />
        </div>
      </figure>
      {children}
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
