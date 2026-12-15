import type { ReactNode } from 'react';
import { ArrowUp, ChartBar, ChatTeardropDots, Code, Drone, GitBranch, Hash, Plus, SidebarSimple, UsersThree } from '@phosphor-icons/react';
import { FlightPrint } from './Halftone';
import { Kite } from './Kite';
import { useScene } from './motion';
import { Term } from './Term';
import { PilotFace } from './PilotFace';

export function WindowBar({ title }: { title: string }) {
  return (
    <div className="window-bar">
      <i aria-hidden="true" /><SidebarSimple />
      {title === 'flight-lab' ? <Hash /> : <GitBranch />}{title}
    </div>
  );
}

function Workspace({ children, simulator = false }: { children: ReactNode; simulator?: boolean }) {
  return (
    <div className="window workspace">
      <div className="rail" aria-hidden="true">
        <div className="group-mark">K</div>
        <Code weight={simulator ? 'bold' : 'regular'} /><ChatTeardropDots weight={simulator ? 'regular' : 'bold'} />
        <div className="maya" />
      </div>
      <div className="channels">
        <strong>{simulator ? 'Threads' : 'Kite Robotics'}</strong>
        {simulator ? <>
          <small>Pinned</small>
          <div className="chosen"><Drone />Land on a pad</div>
          <small>Active</small>
          <div>Train Kite</div><div>Check sensors</div>
        </> : <>
          <small>Channels</small>
          <div className="chosen"><Hash />flight-lab</div>
          <div><Hash />hardware</div>
          <div><Hash />design</div>
        </>}
        <small>Pilots</small>
        <div><PilotFace />Atlas</div><div><PilotFace name="Iris" />Iris</div>
      </div>
      <div className="transcript">
        <WindowBar title={simulator ? 'Land on a moving pad' : 'flight-lab'} />
        {children}
        <div className="composer" aria-hidden="true"><Plus />{simulator ? 'Send a follow-up…' : 'Message #flight-lab'}<ArrowUp /></div>
      </div>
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

const plan: [Speaker, string][] = [
  ['You', '@Atlas Let’s teach Kite to land on a moving pad.'],
  ['Atlas', 'I’ll check the simulator docs. @Iris Can you build the moving pad?'],
  ['Maya Chen', 'Iris, set the pad to 2 m/s. Count touchdown only below 0.2 m/s.'],
  ['Iris', '@Atlas The pad is ready. I added a contact sensor to each skid.'],
  ['Atlas', 'Got it. I’ll use those sensors to check every landing.'],
];

export function Team() {
  const { ref, step, playing } = useScene<HTMLElement>(plan.length, 1250, plan.length - 1, .3, true);
  return (
    <>
      <section id="project">
        <div className="eyebrow">Introducing Nova</div>
        <h2>Trust Nova with your hardest engineering tasks. <span>Control the work from one place.</span></h2>
        <p>We built a reinforcement learning environment for a drone. Follow the team from the first message to the final flight test.</p>
        <small>Project Kite / Simulated case study</small>
        <FlightPrint />
      </section>
      <section id="workspace" className="chapter">
        <div className="narration">
          <span><UsersThree />Team workspace</span>
          <h2>It started in team chat.</h2>
          <p>We brought Atlas, our <Term name="Pilot" />, into the flight lab. Maya brought Iris, her own AI teammate.</p>
          <p>We set the goal. The two Pilots split the work and agreed on how to measure a landing.</p>
        </div>
        <figure ref={ref} className="studio" data-step={step} data-playing={playing}>
          <Workspace>
            {plan.map(([from, text], i) => (
              <Message from={from} key={i} visible={step >= i} stream={playing && step === i && i > 0}>{text}</Message>
            ))}
          </Workspace>
        </figure>
      </section>
    </>
  );
}

export function Briefing() {
  return (
    <section id="brief" className="chapter reverse">
      <div className="narration">
        <span><Drone />Simulator preview</span>
        <h2>Kite learned a shortcut.</h2>
        <p>We asked GPT-6.3 Astra in <Term name="Codex" /> to train the drone. Its neural network earned points for getting close to the pad.</p>
        <p>Watch flight 42. Kite stopped 40 cm above the pad. Hovering earned more points than landing.</p>
      </div>
      <figure className="studio">
        <Workspace simulator>
          <Message from="You">Train Kite on the moving pad. Show me a replay.</Message>
          <div className="run-line"><Code />GPT-6.3 Astra <span>3 files changed</span></div>
          <div className="preview-pane">
            <div>Flight 42 <span>Preview</span></div>
            <Kite />
          </div>
        </Workspace>
      </figure>
    </section>
  );
}

export function Report() {
  const { ref, step, playing } = useScene<HTMLElement>(3, [950, 1250, 0], 2, .3, true);
  return (
    <section id="patch" className="chapter reverse">
      <div className="narration">
        <span><ChartBar />Flight report</span>
        <h2>94 of 100 landed.</h2>
        <p>After 2,400 practice flights, Iris tested Kite on 100 new approaches. Atlas posted the report in the same channel where we made the plan.</p>
      </div>
      <figure ref={ref} className="studio" data-step={step} data-playing={playing}>
        <Workspace>
          <Message from="Atlas">Flight 42 landed at <strong>0.16 m/s</strong>. That’s below Maya’s limit.</Message>
          <div className="results-grid">
            <div className="landings" role="img" aria-label="94 successful landings and six misses">
              {Array.from({ length: 100 }, (_, i) => <i key={i} data-landed={i < 94} />)}
            </div>
            <div><span>94 landed</span><span>6 missed</span></div>
          </div>
          <Message from="Maya Chen" visible={step >= 1}>Save the six misses for our next run.</Message>
          <Message from="Iris" visible={step >= 2} stream={playing && step === 2}>Saved all six replays in kite/misses.</Message>
        </Workspace>
      </figure>
    </section>
  );
}
