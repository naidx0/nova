import { useEffect, useRef } from 'react';
import { Bell, Brain as BrainIcon, Check, DesktopTower, GitBranch, GitFork, Play, ArrowRight, Terminal, Cube, MagnifyingGlass, Hash } from '@phosphor-icons/react';
import { Benchmark } from './Benchmark';
import { useScene } from './motion';
import { Briefing, Report, Team } from './Conversation';
import { Term } from './Term';

const jobs = ['Replay flight 42', 'Patch the reward', 'Verify 100 flights'];
const trace = [
  [Hash, 'Read Maya’s message', 'Maya / Count gentle contact only'],
  [Terminal, 'Look up the simulator docs', 'Firecrawl via MCP / Contact events'],
  [MagnifyingGlass, 'Search flight logs', '100 records / Flight 42 matched'],
  [Cube, 'Inspect the model', 'CAD via MCP / Landing gear'],
  [Terminal, 'Replay flight 42', 'No contact / Reward still rising'],
  [GitBranch, 'Send the replay to the patch thread', 'Replay saved / Patch in progress'],
] as const;

function Threads() {
  const { ref, step, playing } = useScene<HTMLElement>(trace.length, [1250, 1500, 1250, 2700, 1500, 3200], 5);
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
    <section className="chapter" id="threads">
      <div className="narration">
        <span><GitBranch />03 / Pilot threads</span>
        <h2>Watch Atlas work.</h2>
        <p>Atlas splits the work into three <Term name="threads" />. In the first, it uses <Term name="MCP" /> to look up the simulator docs and inspect the landing gear.</p>
        <ol className="jobs">
          {jobs.map((job, i) => (
            <li key={job} data-done={i === 0 && step === 5} data-active={i === (step === 5 ? 1 : 0)}>
              {i === 0 && step === 5 ? <Check /> : <GitBranch />}
              <b>{job}</b>
              <small>{i === 0 ? (step < 5 ? 'Investigating' : 'Reproduced') : i === 1 && step === 5 ? 'In progress' : 'Queued'}</small>
            </li>
          ))}
        </ol>
      </div>
      <figure ref={ref} className="tools" data-step={step} data-playing={playing}>
        <div className="instruction"><i className="atlas" />Atlas / Replay flight 42</div>
        <div className="tool-stage" aria-hidden="true">
          <div className="terminal">
            <code><Terminal /> firecrawl_search</code>
            <code>“simulator landing gear contact”</code>
            <code>↳ docs / contact events</code>
            <code>↳ docs / vertical speed</code>
          </div>
          <div className="replay">
            <code><Terminal /> kite replay 42</code>
            <code>pad_speed　　　 2.00 m/s</code>
            <code>height　　　　　0.40 m</code>
            <code>contact　　　　 false</code>
          </div>
          <div className="channel"><Hash /> flight-lab<blockquote>“Under 0.2 m/s at touchdown. Keep the moving pad in the test.”</blockquote><small>Maya Chen</small></div>
          <div className="handoff">
            <code><Check /> Flight 42 reproduced</code>
            <span>Kite is still scoring with both skids in the air.</span>
            <code><GitBranch /> Patch the reward</code>
          </div>
          <div className="scope" aria-hidden="true">
            <video ref={model} muted playsInline preload="none" src="/desktop/inspection.mp4" />
            <svg viewBox="0 0 480 240" fill="none" stroke="currentColor">
              <path d="M272 152H383M371 152V205M170 205H383" stroke="var(--link)" strokeDasharray="3 3" />
              <text x="382" y="185" fill="var(--link)" stroke="none">40 cm</text>
            </svg>
            <div className="scanner" />
          </div>
          <div className="logs" aria-hidden="true">
            {Array.from({ length: 8 }, (_, i) => <code key={i}>F0{38 + i}　{i === 4 ? 40 : (i * 23 + 48) % 100} cm　{i === 4 ? '0.0' : (i * 3 + 8) / 10} m/s</code>)}
          </div>
        </div>
        <figcaption key={step}><Symbol /><div>{action}<code>{result}</code></div></figcaption>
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
        <span><BrainIcon />04 / Project memory</span>
        <h2>Pick up where you left off.</h2>
        <p>The next morning, <Term name="Brain" /> brings Maya’s rule and the replay into a new session. It flags an overnight edit to the reward code. Does the fix still work?</p>
        <Benchmark name="brain" />
      </div>
      <div className="memory" ref={ref} data-step={step} data-playing={playing}>
        <div className="question">Atlas, what’s left to check?</div>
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
        <output><i className="atlas" />{['Reading Maya’s message…', 'Opening flight 42…', 'Checking reward.ts…', 'reward.ts changed. I’ll rerun flight 42.'][step]}</output>
      </div>
    </section>
  );
}

function Parallax() {
  const { ref, step, playing } = useScene<HTMLDivElement>(4, [950, 1150, 1100, 0], 3, .35, true);
  return (
    <section id="parallax" className="chapter">
      <div className="narration">
        <span><GitFork />05 / Find the cause</span>
        <h2>What caused the hover?</h2>
        <p>Atlas uses <Term name="Parallax" /> to replay flight 42 with different groups of code changes. The hover returns only with the old reward. Atlas replaces it with Maya’s touchdown rule.</p>
        <Benchmark name="parallax" />
      </div>
      <div ref={ref} className="traces drafting" data-playing={playing} data-step={step}>
        <code>Flight 42 / Altitude over time</code>
        <svg viewBox="0 0 510 245" role="img" aria-label="The original flight holds at 40 cm. With the patch, the same approach reaches the pad.">
          {[40, 130, 190].map((y, i) => <g key={y}>
            <path d={'M66 ' + y + 'H488'} stroke="var(--hair)" strokeDasharray="2 4" />
            <text x="56" y={y + 5} fill="var(--text2)" textAnchor="end">{[100, 40, 0][i]} cm</text>
          </g>)}
          <path d="M66 40C160 40 176 130 268 130H488" stroke="var(--bad)" strokeDasharray="5 5" strokeWidth="2" fill="none" />
          <circle cx="488" cy="130" r="4" fill="var(--bad)" />
          <text x="488" y="112" fill="var(--bad)" textAnchor="end">Hover</text>
          {step >= 2 && <g>
            <path d="M268 64V197" stroke="var(--text3)" strokeDasharray="2 4" />
            <text x="280" y="75" fill="currentColor">Reward check</text>
          </g>}
          <g opacity={step === 3 ? 1 : 0}>
            <path pathLength="1" key={step} className="trace" d="M66 40C160 40 184 120 268 130S354 190 430 190H488" stroke="var(--ok)" strokeWidth="3" fill="none" />
            <text x="488" y="218" textAnchor="end" fill="var(--ok)">Touchdown</text>
          </g>
        </svg>
        <div className="revisions" aria-hidden="true">
          {['Camera', 'Lights', 'Reward', 'Sensors'].map((label, i) =>
            <span key={label} data-tested={step >= (i < 2 ? 1 : 2)} data-culprit={i === 2 && step >= 2}>{label}</span>)}
        </div>
        <output>{['Four changes. Kite hovers at 40 cm.', 'Camera and lights ruled out.', 'The distance reward caused the hover.', 'Kite landed with the new rule.'][step]}</output>
        <div className="diff" data-visible={step === 3}>
          <code>− reward = proximity</code>
          <code>+ reward = contact &amp;&amp; speed &lt; 0.2</code>
        </div>
      </div>
    </section>
  );
}

function Connect() {
  const { ref, step } = useScene<HTMLDivElement>(4, 1100);
  return (
    <section id="connect" className="chapter">
      <div className="narration">
        <span><DesktopTower />07 / Remote builds</span>
        <h2>Take the lab with you.</h2>
        <p>With <Term name="Nova Connect" />, send Kite’s build to the lab workstation. Close your laptop and come back to the same thread for the results.</p>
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
    <section id="notify" className="chapter reverse">
      <div className="narration">
        <span><Bell />08 / Mobile concept</span>
        <h2>Approve it on the go.</h2>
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

export function Walkthrough() {
  return (
    <>
      <Briefing />
      <Team />
      <Threads />
      <Brain />
      <Parallax />
      <Report />
      <Connect />
      <Phone />
    </>
  );
}
