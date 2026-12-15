import type { ReactNode } from 'react';
import { ChartBar, Drone, Hash, SidebarSimple, UsersThree } from '@phosphor-icons/react';
import { Kite } from './Kite';
import { useScene } from './motion';
import { Term } from './Term';

function WindowBar({ channel = false }: { channel?: boolean }) {
  return (
    <div className="window-bar">
      <i aria-hidden="true" /><SidebarSimple />
      <span>Kite Robotics</span>
      {channel ? <><Hash />flight-lab</> : <><Drone />Landing simulator</>}
    </div>
  );
}

function Message({ from, visible = true, typing, children }: { from: 'You' | 'Atlas' | 'Maya Chen'; visible?: boolean; typing?: string; children: ReactNode }) {
  return (
    <div className="message" data-speaker={from} data-visible={visible}>
      {from !== 'You' && <div className="sender"><i className={from === 'Atlas' ? 'atlas' : 'maya'} />{from}</div>}
      <div className="bubble">{children}</div>
      {typing && <div className="typing" aria-hidden="true"><i /><i /><i />{typing} typing</div>}
    </div>
  );
}

export function Briefing() {
  return (
    <div id="project">
      <section id="brief" className="chapter">
        <div className="narration">
          <span><Drone />01 / Project Kite / Simulation</span>
          <h2>Land on a moving pad.</h2>
          <p>In <Term name="Codex" />, you ask Astra to train a drone in a simulator. Its neural net earns points for getting close to the pad.</p>
          <p>On flight 42, Kite finds a shortcut. It hovers 40 cm above the pad and keeps scoring.</p>
        </div>
        <figure className="studio">
          <div className="window">
            <WindowBar />
            <Message from="You">Train Kite to land gently. Show me a replay.</Message>
            <Kite />
          </div>
        </figure>
      </section>
    </div>
  );
}

export function Team() {
  const { ref, step, playing } = useScene<HTMLElement>(4, [850, 1500, 1500, 0], 3, .35, true);
  const typing = (index: number) => playing && step === index ? ['Atlas', 'Maya', 'You'][index] : undefined;
  return (
    <section id="workspace" className="chapter reverse">
      <div className="narration">
        <span><UsersThree />02 / Team chat</span>
        <h2>Meet Atlas.</h2>
        <p>Atlas is your <Term name="Pilot" />, an AI teammate in Nova. Ask a question in the team chat and Atlas can check the code while you talk.</p>
        <p>Maya sets a speed limit for touchdown. Atlas turns her message into a test.</p>
      </div>
      <figure ref={ref} className="studio" data-step={step} data-playing={playing}>
        <div className="window">
          <WindowBar channel />
          <Message from="You" typing={typing(0)}>@Atlas Why won’t Kite touch down?</Message>
          <Message from="Atlas" visible={step >= 1} typing={typing(1)}>I checked <code>reward.ts</code>. Every second near the pad earns points. Hovering pays more than landing.</Message>
          <Message from="Maya Chen" visible={step >= 2} typing={typing(2)}>Only count a landing if the skids touch the pad below 0.2 m/s.</Message>
          <Message from="You" visible={step >= 3}>@Atlas Test Maya’s rule on flight 42.</Message>
        </div>
      </figure>
    </section>
  );
}

export function Report() {
  const { ref, step, playing } = useScene<HTMLElement>(3, [750, 1100, 0], 2, .3, true);
  return (
    <section id="patch" className="chapter reverse">
      <div className="narration">
        <span><ChartBar />06 / Flight report</span>
        <h2>94 of 100 landed.</h2>
        <p>After 2,400 practice flights, Atlas tests Kite on 100 new approaches and posts the results where the team started.</p>
      </div>
      <figure ref={ref} className="studio" data-step={step} data-playing={playing}>
        <div className="window">
          <WindowBar channel />
          <Message from="Atlas">Flight 42 landed at <strong>0.16 m/s</strong>. That’s below Maya’s limit.</Message>
          <div className="results-grid">
            <div className="landings" role="img" aria-label="94 successful landings and six misses">
              {Array.from({ length: 100 }, (_, i) => <i key={i} data-landed={i < 94} />)}
            </div>
            <div><span>94 landed</span><span>6 missed</span></div>
          </div>
          <Message from="Maya Chen" visible={step >= 1}>Save the six misses for our next run.</Message>
          <Message from="Atlas" visible={step >= 2}>Saved all six replays in <code>kite/misses</code>.</Message>
        </div>
      </figure>
    </section>
  );
}
