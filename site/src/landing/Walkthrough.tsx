import { Bell, Brain as BrainIcon, ChatCircle, Check, Code, DesktopTower, Drone, GitDiff, GitBranch, Robot, UsersThree, ChartLine, Play, ArrowRight } from '@phosphor-icons/react';
import { Benchmark } from './Benchmark';
import { useScene } from './motion';
import { Kite } from './Kite';

const investigation = [
  ['chat', 'Chat', ChatCircle, 'Astra plots the approach in chat. Kite stalls 40 cm above the pad. You ask Atlas, your flight-testing Pilot, to research why.'],
  ['research', 'Pilot', Robot, 'Atlas compares 100 flight logs with the reward code. On flight 42, a long hover earns more points than a quick landing.'],
  ['team', 'Team', UsersThree, 'Atlas shares the replay in #flight-lab. Maya sets the rule for the next run. The landing gear must touch the pad at less than 0.2 m/s.'],
] as const;
const results = [
  ['changes', 'Changes', GitDiff, 'Review the patch beside the original conversation. The reward now checks for contact and limits vertical speed. A test catches hovering.'],
  ['thread', 'Results', ChartLine, 'After 2,400 training episodes, Kite lands on 94 of 100 test flights. The chart appears beside the code that produced it.'],
  ['report', 'Report', UsersThree, 'Atlas posts the evidence in #flight-lab. Flight 42 touched down at 0.16 m/s. Maya asks to keep the six misses for the next round.'],
] as const;

function Workspace({ mode, review = false }: { mode: string; review?: boolean }) {
  const views = review ? results : investigation;
  const { ref, step: view, select } = useScene<HTMLElement>(views.length, 4200, 0);
  const [file, title, , description] = views[view];
  return (
    <section id={review ? 'patch' : 'workspace'} className="chapter studio">
      <div className="narration">
        <span>{review ? <Code /> : <UsersThree />}{review ? '06 / Evidence' : '02 / Kite Robotics'}</span>
        <h2>{review ? 'Show Maya what changed.' : 'Ask a Pilot to investigate.'}</h2>
        <div role="group" aria-label={review ? 'Patch and results' : 'Workspace view'} className="selector">
          {views.map(([key, label, Symbol], index) => (
            <button key={key} type="button" aria-pressed={index === view} onClick={() => select(index)}>
              <Symbol size={17} />{label}
            </button>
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

const jobs = ['Replay flight 42', 'Patch the reward', 'Verify 100 flights'];
const states = [
  ['Replaying', 'Queued', 'Queued'],
  ['Reproduced', 'Investigating', 'Queued'],
  ['Trace saved', 'Reviewing code', 'Waiting for patch'],
];

function Threads({ mode }: { mode: string }) {
  const { ref, step } = useScene<HTMLElement>(states.length, [1300, 1700, 3200]);
  return (
    <section className="chapter studio reverse" id="threads">
      <div className="narration">
        <span><GitBranch />03 / Pilot threads</span>
        <h2>From a team decision to three threads.</h2>
        <p>Ask Atlas to use Maya’s rule from #flight-lab. It opens a thread for each job. Follow the replay, inspect the patch and see which checks are waiting on code.</p>
        <ol className="jobs">
          {jobs.map((job, i) => (
            <li key={job} data-done={i === 0 && step > 0} data-active={i === Math.min(1, step)}>
              {i === 0 && step > 0 ? <Check /> : <GitBranch />}
              <b>{job}</b>
              <small>{states[step][i]}</small>
            </li>
          ))}
        </ol>
      </div>
      <figure ref={ref}>
        <img width="1130" height="900" src={`/desktop/monitor-${mode}.webp`} alt="Atlas reports the replay, reward patch and verification threads in Nova." />
      </figure>
    </section>
  );
}

const evidence = [
  ['Flight 42', 'Atlas records a hover at 40 cm.'],
  ['src/flight/reward.ts', 'Brain links the finding to the reward code.'],
  ['File changed', 'The saved finding needs another check.'],
  ['Next session', 'Replay flight 42 with Maya’s speed limit.'],
] as const;

function Brain() {
  const { ref, step } = useScene<HTMLDivElement>(evidence.length, 1650);
  return (
    <section id="brain-v2" className="chapter reverse">
      <div className="narration">
        <span><BrainIcon />04 / Brain</span>
        <h2>Pick up where Atlas left off.</h2>
        <p>The next morning, a new session opens with the failed flight, the file Atlas traced it to and Maya’s rule. Brain links each finding to the code so it can flag anything that needs another look.</p>
        <Benchmark name="brain" />
      </div>
      <div className="memory drafting" ref={ref}>
        <code>kite/flight</code>
        <ol>
          {evidence.map(([label, text], i) => (
            <li key={label} data-active={i === step} data-reached={i <= step}>
              <code>{label}</code>
              <p>{text}</p>
            </li>
          ))}
        </ol>
      </div>
    </section>
  );
}

function Parallax() {
  const { ref, step } = useScene<HTMLDivElement>(3, [1700, 2000, 3200]);
  return (
    <section id="parallax" className="chapter">
      <div className="narration">
        <span><GitBranch />05 / Parallax</span>
        <h2>Which change taught Kite to hover?</h2>
        <p>Parallax replays flight 42 against groups of code changes. The failure follows the reward calculation, even when the wind and pad speed stay the same.</p>
        <Benchmark name="parallax" />
      </div>
      <div ref={ref} className="traces drafting" data-step={step}>
        <code>Flight 42 / Height above pad</code>
        <svg viewBox="0 0 510 245" role="img" aria-label="The original flight holds at 40 cm. With the patch, the same approach reaches the pad.">
          {[40, 130, 190].map((y, i) => <g key={y}>
            <path d={'M66 ' + y + 'H488'} stroke="var(--hair)" strokeDasharray="2 4" />
            <text x="56" y={y + 5} fill="var(--text2)" textAnchor="end">{[100, 40, 0][i]} cm</text>
          </g>)}
          <path d="M66 40C160 40 176 130 268 130H488" stroke="var(--bad)" strokeDasharray="5 5" strokeWidth="2" fill="none" />
          <circle cx="488" cy="130" r="4" fill="var(--bad)" />
          <text x="488" y="112" fill="var(--bad)" textAnchor="end">Hover</text>
          {step >= 1 && <g>
            <path d="M268 64V197" stroke="var(--text3)" strokeDasharray="2 4" />
            <text x="280" y="75" fill="currentColor">Reward changes</text>
          </g>}
          {step === 2 && <g>
            <path pathLength="1" className="trace" d="M66 40C160 40 184 120 268 130S354 190 430 190H488" stroke="var(--ok)" strokeWidth="3" fill="none" />
            <text x="488" y="218" textAnchor="end" fill="var(--ok)">Touchdown</text>
          </g>}
        </svg>
        <output>{['Baseline / Hover at 40 cm', 'Isolated / Distance earns points', 'Patched / Kite landed on the pad'][step]}</output>
      </div>
    </section>
  );
}

function Connect() {
  const { ref, step } = useScene<HTMLDivElement>(4, 1100);
  return (
    <section id="connect" className="chapter reverse">
      <div className="narration">
        <span><DesktopTower />07 / Nova Connect</span>
        <h2>Take the lab with you.</h2>
        <p>Send the final build checks to your paired workstation and close your laptop. Reconnect later to see the result in the same workspace.</p>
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
        <output>{['Send flight tests', 'Reuse compiled code', 'Replay 100 flights', 'Landing check passed'][step]}</output>
      </div>
    </section>
  );
}

function Phone() {
  const { ref, step, select, playing } = useScene<HTMLDivElement>(5, [1500, 2100, 850, 850, 1700], 0, .12);
  const stages = ['View results', 'Approve build', 'Building', 'Checking', 'Build complete'];
  const next = () => select(step === 0 ? 1 : step === 1 && !playing ? 4 : (step + 1) % stages.length);
  return (
    <section id="notify" className="chapter">
      <div className="narration">
        <span><Bell />08 / Mobile concept</span>
        <h2>Approve the build on the way home.</h2>
        <p>The check passes as you leave the lab. Tap the notification to see the results and approve the simulator build for Maya.</p>
      </div>
      <div className="phone-stage">
        <div ref={ref} className="phone" data-playing={playing} data-step={step} data-open={step > 0}>
          <div className="screen">
            <div className="island" />
            <div className="time">9:41</div>
            {step >= 2 && (
              <ol className="pipeline">
                {['Approved', 'Compiled', 'Flight checks passed'].map((label, i) =>
                  <li key={label} data-done={step >= i + 2}>{step >= i + 2 ? <Check /> : <Play />}{label}</li>)}
              </ol>
            )}
            <button className="alert" type="button" onClick={next} disabled={playing && (step === 2 || step === 3)}>
              <img src="/desktop/icon-32.png" width="32" height="32" alt="Nova" />
              <span key={step}><b>Kite</b><small>now</small><br />
                {['Flight tests finished.', '94 of 100 landed. Build the simulator?', 'Compiling simulator…', 'Running flight checks…', 'Simulator ready to download.'][step]}
                <strong>{stages[step]}{step < 2 && <ArrowRight />}</strong>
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
      <div className="systems" id="project">
        <h2>Trust Nova to tackle your hardest challenges.</h2>
        <p>Follow a simulated project from the first prompt to a team build.</p>
      </div>
      <section className="chapter briefing" id="brief">
        <div className="narration">
          <span><Drone />01 / Project Kite / Simulation</span>
          <h2>Teach a drone to land on a moving pad.</h2>
          <p>You ask GPT‑6.3 Astra to build a simulator in Nova and train a neural network with reinforcement learning. The first model learns a shortcut.</p>
          <p>It scores points without ever landing.</p>
        </div>
        <Kite />
      </section>
      <Workspace mode={mode} />
      <Threads mode={mode} />
      <Brain />
      <Parallax />
      <Workspace mode={mode} review />
      <Connect />
      <Phone />
    </>
  );
}
