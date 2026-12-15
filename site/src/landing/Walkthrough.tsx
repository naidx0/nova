import { Benchmark } from './Benchmark';
import { useScene } from './motion';
import { Icon } from '@/brand/Icon';
import { Kite } from './Kite';

const views = [
  ['thread', 'Threads', 'Follow Astra’s training run. The chart in the thread shows how often Kite lands in each batch of 100 test flights.'],
  ['changes', 'Changes', 'Read the patch beside the conversation. The reward now requires contact with the pad and a gentle descent.'],
  ['overview', 'Overview', 'Check the branch, changed files and remaining plan capacity before starting another run.'],
] as const;

function Workspace({ mode }: { mode: string }) {
  const { ref, step: view, select } = useScene<HTMLElement>(views.length, 3000, 0);
  const [file, title, description] = views[view];
  return (
    <section className="chapter studio" aria-label="Desktop preview">
      <div className="narration">
        <code>kite/flight</code>
        <h2>From prompt to patch.</h2>
        <div role="group" aria-label="Workspace view" className="selector">
          {views.map(([key, label], index) => (
            <button key={key} type="button" aria-pressed={index === view} onClick={() => select(index)}>{label}</button>
          ))}
        </div>
        <p>{description}</p>
      </div>
      <figure ref={ref} data-step={view} data-view={file}>
        <img key={file} width="1130" height="900" src={`/desktop/${file}-${mode}.webp`} alt={`Nova desktop showing Kite in ${title}`} />
        <figcaption>{title}</figcaption>
      </figure>
    </section>
  );
}

function Brain() {
  const { ref, step } = useScene<HTMLDivElement>(3);
  const notes = ['Kite earns points for hovering above the pad.', 'The reward changed. Check the old observation against the patch.', 'Touchdown now requires pad contact and a descent below 0.2 m/s.'];
  return (
    <section id="brain-v2" className="chapter reverse">
      <div className="narration">
        <span>Brain</span>
        <h2>Keep the reasoning with the code.</h2>
        <p>Kite found a shortcut. It earns points just for staying close to the pad. Brain saves that finding with the file, flags it when the code changes and gives the next agent a place to start.</p>
        <Benchmark name="brain" />
      </div>
      <div className="memory drafting" ref={ref}>
        <code>src/flight/reward.ts</code>
        <pre><code>{`function reward(step) {
  const stable = step.onPad &&
    Math.abs(step.speedZ) < 0.2
  return stable ? 1 : 0
}`}</code></pre>
        <div className="note">
          <Icon name="file-text" />
          <div><b>{['Observation saved', 'Review needed', 'Ready for handoff'][step]}</b><p key={step}>{notes[step]}</p></div>
        </div>
      </div>
    </section>
  );
}

function Parallax() {
  const { ref, step } = useScene<HTMLDivElement>(3, 2400);
  return (
    <section id="parallax" className="chapter">
      <div className="narration">
        <span>Parallax</span>
        <h2>Find out why Kite stopped landing.</h2>
        <p>Give Parallax a flight that passed and one that failed. It tests groups of changes against the same flight to isolate the line that rewarded hovering.</p>
        <Benchmark name="parallax" />
      </div>
      <div ref={ref} className="traces drafting" data-step={step}>
        <code>tests/flight.test.ts</code>
        <svg viewBox="0 0 510 248" role="img" aria-label="Height above pad. The failed flight stays airborne while the corrected flight lands.">
          {[42, 92, 142, 192].map(y => <path key={y} d={'M20 ' + y + 'H485'} stroke="var(--border)" strokeDasharray="3 5" />)}
          <path d="M20 42C142 42 152 146 244 146S420 140 485 141" stroke="var(--bad)" strokeDasharray="4 4" strokeWidth="2" fill="none" />
          {step > 0 && <path d="M244 64V192" stroke="currentColor" strokeDasharray="2 4" />}
          {step === 2 && <path pathLength="1" className="trace" d="M20 42C142 42 166 138 244 146S340 192 390 192H485" stroke="var(--ok)" strokeWidth="3" fill="none" />}
          <g fill="currentColor">
            <text x="20" y="24">Height above pad</text>
            <text x="485" y="122" textAnchor="end" fill="var(--bad)">Hover</text>
            <text x="20" y="222">Start</text>
            <text x="485" y="222" textAnchor="end">Touchdown</text>
          </g>
        </svg>
        <output>{['Failed / Kite hovers above the pad', 'Found / Proximity earns points', 'Passed / Kite landed on the pad'][step]}</output>
      </div>
    </section>
  );
}

function Connect() {
  const { ref, step } = useScene<HTMLDivElement>(4, 2000);
  return (
    <section id="connect" className="chapter reverse">
      <div className="narration">
        <span>Nova Connect</span>
        <h2>Your computers, one workspace.</h2>
        <p>Write on your laptop. Send a check to a paired workstation and reconnect for the result. A warm worktree reuses compiled code so the check can finish sooner.</p>
        <Benchmark name="worktree" />
      </div>
      <div ref={ref} className="network drafting" data-step={step}>
        <svg viewBox="0 0 540 320" fill="none" stroke="currentColor" strokeWidth="1.5" role="img" aria-label="Laptop and workstation connected through Nova">
          <path d="M108 155H432M270 40V280" strokeDasharray="2 6" opacity=".5" />
          <g className="relay" strokeDasharray="1 5" opacity=".6">
            <path d="M105 155Q270 -4 435 155Q270 314 105 155Z" />
            <path d="M105 155Q270 76 435 155Q270 234 105 155Z" />
          </g>
          <path className="route" d="M105 155C175 10 365 10 435 155C365 300 175 300 105 155Z" />
          <path className="packet" pathLength="1" d="M105 155C175 10 365 10 435 155C365 300 175 300 105 155Z" />
          <g fill="var(--ground)">
            <circle cx="270" cy="46.25" r="5" />
            <circle cx="270" cy="263.75" r="5" />
            <circle cx="270" cy="155" r="54" strokeDasharray="2 5" />
            <rect x="70" y="130" width="70" height="46" rx="4" />
            <path d="M59 176H151L145 182H65Z" />
            <rect x="414" y="122" width="42" height="65" rx="5" />
            <circle cx="435" cy="146" r="12" />
            <path d="M425 174H445M430 167H440" />
          </g>
          <g stroke="none" textAnchor="middle" fill="currentColor">
            <text x="105" y="213">Laptop</text><text x="435" y="213">Workstation</text>
          </g>
        </svg>
        <output>{['Laptop / Dispatch flight tests', 'Workstation / Prepare worktree', 'Workstation / Replay 100 flights', 'Laptop / Landing check passed'][step]}</output>
      </div>
    </section>
  );
}

function Phone() {
  const { ref, step, select, playing } = useScene<HTMLDivElement>(5, 2300, 0);
  const stages = ['View results', 'Approve build', 'Building', 'Checking', 'Build complete'];
  const next = () => select(step === 0 ? 1 : step === 1 && !playing ? 4 : (step + 1) % stages.length);
  return (
    <section id="notify" className="chapter">
      <div className="narration">
        <span>Mobile concept</span>
        <h2>Approve the build on the way home.</h2>
        <p>Imagine the workstation finishing while you’re out. Review the flight results on your phone, approve the build and follow the checks through to the finished simulator.</p>
      </div>
      <div className="phone-stage">
        <div ref={ref} className="phone" data-playing={playing} data-step={step} data-open={step > 0}>
          <div className="screen">
            <div className="island" />
            <div className="time">9:41</div>
            {step >= 2 && (
              <ol className="pipeline">
                {['Approved', 'Compiled', 'Flight checks passed'].map((label, i) =>
                  <li key={label} data-done={step >= i + 2}>{label}</li>)}
              </ol>
            )}
            <button className="alert" type="button" onClick={next} disabled={playing && (step === 2 || step === 3)}>
              <img src="/desktop/icon-32.png" width="32" height="32" alt="Nova" />
              <span key={step}><b>Kite</b><small>now</small><br />
                {['Flight tests finished.', '94 of 100 landed. Build the simulator?', 'Compiling simulator…', 'Running flight checks…', 'Simulator ready to download.'][step]}
                <strong>{stages[step]}</strong>
              </span>
            </button>
          </div>
        </div>
      </div>
    </section>
  );
}

export function Walkthrough({ mode }: { mode: string }) {
  return (
    <>
      <section id="project" className="chapter">
        <div className="narration">
          <span>Project Kite / Simulation demo</span>
          <h2>Trust Nova to tackle your hardest challenges.</h2>
          <p>Give GPT‑6.3 Astra a challenge in Nova. Build a reinforcement learning environment and train a neural network to land a drone on a moving pad.</p>
          <p>Watch Kite learn to match the pad’s speed, then touch down.</p>
        </div>
        <Kite />
      </section>
      <div id="workspace">
        <Workspace mode={mode} />
      </div>
      <div className="systems">
        <h2>Three systems behind the run.</h2>
        <p>Kite is a simulation. The benchmarks below come from local tests of the new runtime.</p>
      </div>
      <Brain />
      <Parallax />
      <Connect />
      <Phone />
    </>
  );
}
