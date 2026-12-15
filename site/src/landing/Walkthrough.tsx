import { useEffect, useRef, useState } from 'react';
import { Bell, Brain as BrainIcon, Check, DesktopTower, GitBranch, GitFork, Play, ArrowRight, Terminal, Cube, MagnifyingGlass, Hash } from '@phosphor-icons/react';
import { Benchmark } from './Benchmark';
import { useScene } from './motion';
import { Overview } from './Overview';
import { Briefing, Composer, Report, Research, Team, WindowBar } from './Conversation';
import { PilotFace } from './PilotFace';
import { Term } from './Term';

const jobs = ['Replay flight 42', 'Patch the reward', 'Verify 100 flights'];
const trace = [
  [Hash, 'Read Maya’s message', 'Maya / Count gentle contact only'],
  [Terminal, 'Look up the simulator docs', 'Firecrawl via MCP / Contact events'],
  [MagnifyingGlass, 'Search flight logs', '100 records / Flight 42 matched'],
  [Cube, 'Inspect the model', 'CAD via MCP / Landing gear'],
  [Terminal, 'Replay flight 42', 'No contact / Reward still rising'],
  [GitBranch, 'Share the replay', 'Atlas sent Iris the failing test'],
  [GitBranch, 'Prepare a fix', 'Maya’s rule added to reward.ts'],
  [Check, 'Stage the test flights', 'Iris queued 100 new approaches'],
] as const;

function Threads() {
  const [selected, choose] = useState<number>();
  const { ref, step: automatic, playing } = useScene<HTMLElement>(trace.length, [1250, 1550, 1400, 2700, 1500, 1800, 2400, 2800]);
  const step = selected ?? automatic;
  const job = Math.max(0, step - 5);
  const owner = job === 2 ? 'Iris' : 'Atlas';
  const [Symbol, action, result] = trace[step];
  const model = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const video = model.current!;
    if (playing && step === 3) {
      video.currentTime = 0;
      video.playbackRate = 1.2;
      void video.play().catch(() => { /* The gap measurement remains available. */ });
    }
    return () => video.pause();
  }, [step, playing]);
  return (
    <section className="chapter wide" id="threads">
      <div className="narration">
        <span><GitBranch />Thread activity</span>
        <h2>Follow every step.</h2>
        <p>Open a thread to inspect commands, tool calls and edits. Atlas monitored the run while Iris prepared the tests. We sent the changes to <a href="#parallax">Parallax</a> for review.</p>
      </div>
      <figure ref={ref} className="tools" data-step={step} data-playing={playing}>
        <div className="window inspector">
          <div className="job-pane">
            <strong><GitBranch />Threads</strong>
            <ol className="jobs">
              {jobs.map((label, i) => (
                <li key={label}>
                  <button type="button" aria-pressed={job === i} onClick={() => choose(i + 5)}>
                    <b>{label}</b>
                    <small><DesktopTower />Kite
                      <span>{i < job ? 'Done' : i > job ? 'Queued' : ['Inspecting', 'Editing', 'Preparing'][i]}</span>
                    </small>
                  </button>
                </li>
              ))}
            </ol>
            <a href="#brain-v2"><BrainIcon />Project memory</a>
          </div>
          <div className="trace-list">
            <WindowBar title={jobs[job]} />
            <div className="message" data-speaker="You"><div className="bubble">{['Why does Kite stop above the pad?', 'Use Maya’s touchdown rule.', 'Prepare 100 test flights.'][job]}</div></div>
            <div className="sender"><PilotFace name={owner} />{owner}</div>
            {trace.map(([Icon, label], i) => (
              <button type="button" className="event" key={label} data-current={step === i} data-done={step > i}
                aria-pressed={step === i} onClick={() => choose(i)}>
                {step > i ? <Check /> : <Icon />}{label}
              </button>
            ))}
            <Composer />
          </div>
          <div className="tool-output">
            <div className="window-bar"><Symbol />{action}</div>
            <div className="tool-stage">
              <div className="terminal" aria-hidden={step !== 1}>
                <code><Terminal /> firecrawl_search</code>
                <code>“simulator landing gear contact”</code>
                <code>↳ docs / contact events</code>
                <code>↳ docs / vertical speed</code>
              </div>
              <div className="replay" aria-hidden={step !== 4}>
                <code><Terminal /> kite replay 42</code>
                <pre>{`altitude  ▇▇▆▅▃▂▂▂▂  40 cm

  ─┬─  Kite     0.00 m/s
   ┆   contact  false
══════ pad    → 2.00 m/s`}</pre>
              </div>
              <div className="channel" aria-hidden={step !== 0}><Hash /> flight-lab<blockquote>“Under 0.2 m/s at touchdown. Keep the moving pad in the test.”</blockquote><small>Maya Chen</small></div>
              <div className="handoff" aria-hidden={step !== 5}>
                <code><Check /> Flight 42 reproduced</code>
                <span>Kite is still scoring with both skids in the air.</span>
                <code><GitBranch /> Patch the reward</code>
              </div>
              <div className="patch-code" aria-hidden={step !== 6}>
                <code>src/flight/reward.ts</code>
                <code>− return 1 / (1 + distance)</code>
                <code>+ return contact</code>
                <code>+   &amp;&amp; speed &lt; 0.2</code>
              </div>
              <div className="test-plan" aria-hidden={step !== 7}>
                <PilotFace name="Iris" />
                <strong>100 test flights queued</strong>
                <div className="test-grid" aria-hidden="true">{Array.from({ length: 100 }, (_, i) => <i key={i} />)}</div>
                <code>10 pad speeds × 10 wind speeds</code>
                <span>Waiting for the reward check</span>
              </div>
              <div className="scope" aria-hidden={step !== 3}>
                <video ref={model} muted playsInline preload="none" poster="/desktop/hover.jpg" src="/desktop/inspection.mp4" />
                <svg viewBox="0 0 480 240" fill="none" stroke="currentColor">
                  <path d="M272 152H383M371 152V205M170 205H383" stroke="var(--link)" strokeDasharray="3 3" />
                  <text x="382" y="185" fill="var(--link)" stroke="none">40 cm</text>
                </svg>
                <div className="scanner" />
              </div>
              <div className="logs" aria-hidden={step !== 2}>
                {Array.from({ length: 8 }, (_, i) => <code key={i}>F0{38 + i}　{i === 4 ? 40 : (i * 23 + 48) % 100} cm　{i === 4 ? '0.0' : (i * 3 + 8) / 10} m/s</code>)}
              </div>
            </div>
            <div className="trace-result" key={step}>{result}</div>
          </div>
        </div>
        <figcaption>
          <span>{selected != null ? 'Viewing a thread' : 'Kite Robotics / Flight lab'}</span>
          {selected != null && <button type="button" onClick={() => choose(undefined)}><Play />Resume walkthrough</button>}
        </figcaption>
      </figure>
    </section>
  );
}

const records = [
  ['Maya’s rule', 'Below 0.2 m/s'],
  ['Flight 42', '40 cm hover'],
  ['reward.ts', 'File changed'],
];

function Brain() {
  const { ref, step, playing } = useScene<HTMLDivElement>(4, [750, 750, 900, 3400]);
  return (
    <section id="brain-v2" className="chapter reverse">
      <div className="narration">
        <span><BrainIcon />Project memory</span>
        <h2>Pick up where you left off.</h2>
        <p><Term name="Brain" /> keeps project decisions linked to their sources across <Term name="threads" />. When we came back, Nova showed us Maya’s original message, the failed run and the file that changed.</p>
        <Benchmark name="brain" />
      </div>
      <div className="memory" ref={ref} data-step={step} data-playing={playing}>
        <div className="question">What should we check before merging?</div>
        <svg viewBox="0 0 560 314" role="img" aria-label="Brain connects Maya’s rule, the replay and the edited file to the new session.">
          <defs>
            <pattern id="bits" width="7" height="7" patternUnits="userSpaceOnUse" patternTransform="skewY(25)">
              <rect width="3" height="3" fill="currentColor" />
            </pattern>
            <path id="plane" d="M0 -57 116 0 0 57 -116 0Z" />
          </defs>
          {records.map(([label, text], i) => (
            <g className="query" key={label} data-on={i <= step}>
              <text x="8" y={46 + 102 * i}>{label}</text>
              <text x="8" y={73 + 102 * i}>{text}</text>
              <path id={'stream' + i} d={`M185 ${55 + i * 102} H216 L263 ${93 + i * 64} H308`} />
              <use href={'#stream' + i} />
            </g>
          ))}
          {records.map(([label], i) => (
            <g key={label} transform={'translate(424 ' + (93 + 64 * i) + ')'}>
              <g className="layer" data-on={i <= step}>
                <path d="M-116 0 0 57 116 0V10L0 67 -116 10Z" fill="var(--selected)" stroke="currentColor" />
                <use href="#plane" fill="var(--ground)" stroke="currentColor" />
                <use href="#plane" fill="url(#bits)" opacity=".42" />
                <path d="M-100 0 0 49 100 0" stroke="currentColor" fill="none" />
                <rect x="-30" y="-30" width="60" height="60" transform="scale(1 .5) rotate(45)" fill="var(--ground)" stroke="currentColor" />
                <image href="/desktop/orbital-aperture.svg" x="-26" y="-14" width="52" height="28" preserveAspectRatio="none" />
                <path d="M42 41 61 32M66 30 71 27" stroke="currentColor" strokeWidth="4" />
              </g>
            </g>
          ))}
        </svg>
        <div className="sources">
          {['Maya in #flight-lab', 'Flight 42 replay', 'reward.ts'].map((source, i) => (
            <a href={['#workspace', '#brief', '#parallax'][i]} key={source} data-on={step >= i}>{source}<ArrowRight /></a>
          ))}
        </div>
        <output><PilotFace />{['Reading Maya’s message…', 'Opening flight 42…', 'Checking reward.ts…', 'reward.ts changed. Recheck touchdown below 0.2 m/s.'][step]}</output>
      </div>
    </section>
  );
}

function Parallax() {
  const { ref, step, playing } = useScene<HTMLDivElement>(4, [950, 1150, 1100, 0], 3, .35, true);
  return (
    <section id="parallax" className="chapter">
      <div className="narration">
        <span><GitFork />Change review</span>
        <h2>Audit the agent’s changes.</h2>
        <p><Term name="Parallax" /> compares two Git revisions and runs the same check on groups of changes. It narrowed the failure to <code>reward.ts</code> and verified that requiring contact fixed it.</p>
        <Benchmark name="parallax" />
      </div>
      <div ref={ref} className="traces drafting" data-playing={playing} data-step={step}>
        <div className="revision-head"><GitBranch />kite/flight <ArrowRight /> main <span>4 changes</span></div>
        <code>Test / Flight 42 touchdown</code>
        <svg viewBox="0 0 510 245" role="img" aria-label="The original flight holds at 40 cm. With the patch, the same approach reaches the pad.">
          {[40, 130, 190].map((y, i) => <g key={y}>
            <path d={'M88 ' + y + 'H488'} stroke="var(--hair)" strokeDasharray="2 4" />
            <text x="76" y={y + 5} fill="var(--text2)" textAnchor="end">{[100, 40, 0][i]} cm</text>
          </g>)}
          <path d="M88 40C160 40 176 130 268 130H488" stroke="var(--bad)" strokeDasharray="5 5" strokeWidth="2" fill="none" />
          <circle cx="488" cy="130" r="4" fill="var(--bad)" />
          <text x="488" y="112" fill="var(--bad)" textAnchor="end">Hover</text>
          {step >= 2 && <g>
            <path d="M268 64V197" stroke="var(--text3)" strokeDasharray="2 4" />
            <text x="280" y="75" fill="currentColor">Reward check</text>
          </g>}
          <g opacity={step === 3 ? 1 : 0}>
            <path pathLength="1" key={step} className="trace" d="M88 40C160 40 184 120 268 130S354 190 430 190H488" stroke="var(--ok)" strokeWidth="3" fill="none" />
            <text x="488" y="218" textAnchor="end" fill="var(--ok)">Touchdown</text>
          </g>
        </svg>
        <div className="revisions">
          {['Camera', 'Lights', 'Reward', 'Sensors'].map((label, i) =>
            <span key={label} data-tested={step >= (i < 2 ? 1 : 2)} data-culprit={i === 2 && step >= 2}>{label}<small>{step < (i < 2 ? 1 : 2) ? 'Testing' : i === 2 ? 'Hover' : 'Clear'}</small></span>)}
        </div>
        <output>{['Four changes. Kite hovers at 40 cm.', 'Camera and lights ruled out.', 'The distance reward caused the hover.', 'Kite landed with the new rule.'][step]}</output>
        <div className="diff" data-visible={step === 3}>
          <code>− reward = 1 / (1 + distance)</code>
          <code>+ reward = contact &amp;&amp; speed &lt; 0.2</code>
        </div>
      </div>
    </section>
  );
}

function Connect() {
  const { ref, step } = useScene<HTMLDivElement>(4, 740);
  return (
    <section id="connect" className="chapter">
      <div className="narration">
        <span><DesktopTower />Remote builds</span>
        <h2>Switch machines. Keep your place.</h2>
        <p>Pair your computers with <Term name="Nova Connect" />. Maya started the build on the lab workstation, closed her laptop and reopened the same thread to review the result.</p>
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
        <output>{['Laptop sends the build', 'Lab workstation connected', 'Running flight checks', 'Checks passed on the workstation'][step]}</output>
      </div>
    </section>
  );
}

function Phone() {
  const { ref, step, select, playing } = useScene<HTMLDivElement>(5, [1500, 2100, 850, 850, 1700], 0, .12);
  const stages = ['View results', 'Approve build', 'Building', 'Checking', 'Build complete'];
  const next = () => select(step === 0 ? 1 : step === 1 && !playing ? 4 : (step + 1) % stages.length);
  return (
    <section id="notify" className="chapter reverse">
      <div className="narration">
        <span><Bell />Mobile concept</span>
        <h2>Approve it on the go.</h2>
        <p>The checks finished on the way home. Tap the notification to review the results and approve the simulator build.</p>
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

export function Walkthrough({ dark }: { dark: boolean }) {
  return (
    <>
      <Overview dark={dark} />
      <Team />
      <Research />
      <Briefing />
      <Threads />
      <Brain />
      <Parallax />
      <Report />
      <Connect />
      <Phone />
    </>
  );
}
