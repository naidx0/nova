import { useState, type ReactNode } from 'react';
import { ArrowUp, ChartBar, Check, Code, Cursor, FileText, GitBranch, Hash, MagnifyingGlass, NotePencil, Plus, SidebarSimple, UsersThree } from '@phosphor-icons/react';
import { Kite } from './Kite';
import { useScene } from './motion';
import { Term } from './Term';
import { PilotFace } from './PilotFace';

export function WindowBar({ title }: { title: string }) {
  return <div className="window-bar"><SidebarSimple /><GitBranch />{title}</div>;
}

export function Composer({ channel, task }: { channel?: string; task?: boolean }) {
  return (
    <div className="composer" aria-hidden={!task}>
      {channel ? 'Message ' + channel : 'Send a follow-up…'}
      <div>
        <Plus />
        {task && <a href="#brief"><NotePencil />Task<Cursor className="task-pointer" weight="fill" aria-hidden="true" /></a>}
        {!channel && <small>GPT-6.3 Astra <span>High</span></small>}
        <ArrowUp />
      </div>
    </div>
  );
}

function Conversation({ children, direct = false }: { children: ReactNode; direct?: boolean }) {
  return (
    <div className="window conversation">
      <div className="window-bar">
        <SidebarSimple />{direct ? <><PilotFace />Atlas</> : <><Hash />flight-lab</>}
        <span>Details</span>
      </div>
      {children}
      <Composer channel={direct ? 'Atlas' : '#flight-lab'} task={direct} />
    </div>
  );
}

type Speaker = 'You' | 'Atlas' | 'Maya Chen' | 'Iris';

function Message({ from, visible = true, stream, children }: { from: Speaker; visible?: boolean; stream?: boolean; children: ReactNode }) {
  return (
    <div className="message" data-speaker={from} data-visible={visible}>
      {from !== 'You' && <div className="sender">{from === 'Maya Chen' ? <i className="maya" /> : <PilotFace name={from} />}{from}</div>}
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
        <span><UsersThree />Team workspace</span>
        <h2>Start with your team.</h2>
        <p>Make a plan in a channel. Bring in a <Term name="Pilot" /> to document decisions and research open questions while your team keeps talking.</p>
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
  const { ref, step, playing } = useScene<HTMLElement>(5, [700, 950, 1400, 1100, 0], 4, .32, true);
  return (
    <section id="research" className="chapter reverse">
      <div className="narration">
        <span><PilotFace />Pilot chat</span>
        <h2>Turn research into a task.</h2>
        <p>Atlas searched the simulator docs through <Term name="MCP" /> and wrote a test plan around Maya’s rule. We selected <strong>Task</strong> to send the plan to a coding thread.</p>
      </div>
      <figure ref={ref} className="studio crop research" data-step={step} data-playing={playing}>
        <Conversation direct>
          <Message from="You">How can we tell a landing from a hover?</Message>
          <div className="lookup"><MagnifyingGlass />{step === 0 ? 'Searching simulator docs…' : 'Found contact sensors and vertical speed'}</div>
          <Message from="Atlas" visible={step >= 1} stream={playing && step === 1}>Read both skid sensors at touchdown, then check vertical speed. I added Maya’s limit to the test plan.</Message>
          <div className="research-doc" data-visible={step >= 2}>
            <strong><FileText />landing.md</strong>
            <span>Require contact on both skids.</span>
            <Rule />
            <small>Sources / #flight-lab and simulator docs</small>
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
  const [source, showSource] = useState(false);
  const { ref, step, playing } = useScene<HTMLElement>(4, [460, 620, 740, 0], 3, .24, true);
  return (
    <section id="brief" className="chapter wide">
      <div className="narration">
        <span><Code />Coding threads</span>
        <h2>See the code run.</h2>
        <p>We asked <Term name="Codex" /> to build the drone simulator from Atlas’s plan. In Nova’s preview, we spotted the problem. Kite earned points for hovering.</p>
      </div>
      <figure ref={ref} className="window coding" data-playing={playing} data-step={step}>
        <div className="coding-chat">
          <WindowBar title="Build the landing simulator" />
          <Message from="You"><span className="attachment"><FileText />landing.md</span>Build a training environment from this plan. Show me a flight.</Message>
          <div className="lookup" data-visible={step >= 1}><Check />Read landing.md</div>
          <div className="lookup" data-visible={step >= 2}><Check />Ran the simulator</div>
          <div className="reply" data-visible={step >= 3}>Kite stopped 40 cm above the pad. The reward keeps increasing without contact.</div>
          <div className="files" data-visible={step >= 2}>
            <strong>3 files changed</strong>
            {['simulator.ts', 'reward.ts', 'flight.test.ts'].map((file, i) =>
              <div key={file}><FileText />{file}<span>+{[38, 24, 46][i]}</span></div>)}
          </div>
          <Composer />
          <div className="branch"><GitBranch />kite/flight <span>Codex</span></div>
        </div>
        <div className="preview-pane">
          <div className="window-bar">Flight 42
            <button type="button" aria-pressed={!source} onClick={() => showSource(false)}>Preview</button>
            <button type="button" aria-pressed={source} onClick={() => showSource(true)}>Source</button>
          </div>
          <div hidden={source}><Kite /></div>
          {source && <pre><code>{`// src/flight/reward.ts
// Original training rule
function reward(distance: number) {
  return 1 / (1 + distance)
}

// Flight 42
// distance    0.40 m
// contact     false
// reward      +0.71 per step`}</code></pre>}
          <a href="#threads">Review the run <GitBranch /></a>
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
        <span><ChartBar />Shared results</span>
        <h2>Report back to the team.</h2>
        <p>Iris ran 100 new approaches. Atlas posted the results in the original channel, so Maya could review the misses and decide what to test next.</p>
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
