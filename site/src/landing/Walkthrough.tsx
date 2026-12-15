import { useEffect, useRef, useState } from 'react';
import { Bell, Brain as BrainIcon, ChatCircle, Check, Code, DesktopTower, Drone, GitDiff, GitBranch, NavigationArrow, UsersThree, ChartLine, Play, ArrowRight, Cursor, Terminal, Cube, MagnifyingGlass, Hash, Database } from '@phosphor-icons/react';
import { Benchmark } from './Benchmark';
import { useScene } from './motion';
import { Kite } from './Kite';

const investigation = [
  ['chat', 'Chat', ChatCircle, 'The chart shows Kite stopping 40 cm above the pad. Ask Atlas, your AI teammate, to find out why.', 72, 47, '40 cm above the pad'],
  ['research', 'Pilot', NavigationArrow, 'Atlas reads 100 flight logs and checks the code. A long hover earns more points than a quick landing.', 59, 74, 'Flight 42 repeats the mistake'],
  ['team', 'Team', UsersThree, 'Atlas shares the replay in #flight-lab. Maya wants the drone to touch the pad at less than 0.2 m/s.', 56, 63, 'Maya’s rule / Under 0.2 m/s'],
] as const;

const results = [
  ['changes', 'Changes', GitDiff, 'Open the change in Nova. Kite now earns points only when it touches the pad gently.', 81, 48, 'Contact required'],
  ['thread', 'Results', ChartLine, 'After 2,400 practice runs, Kite lands in 94 of 100 test flights. The chart appears right in the conversation.', 88, 64, '94 of 100 landed'],
  ['report', 'Report', UsersThree, 'Atlas posts the replay in #flight-lab. Maya keeps the six misses for the next round.', 52, 40, 'Flight 42 / Landed at 0.16 m/s'],
] as const;

function Workspace({ mode, review = false }: { mode: string; review?: boolean }) {
  const views = review ? results : investigation;
  const [manual, setManual] = useState(false);
  const { ref, step: view, select, playing } = useScene<HTMLElement>(views.length, 4500, 0, .35, manual);
  const [, title, , description, x, y, finding] = views[view];
  return (
    <section id={review ? 'patch' : 'workspace'} className="chapter studio">
      <div className="narration">
        <span>{review ? <Code /> : <UsersThree />}{review ? '06 / Flight report' : '02 / Meet Atlas'}</span>
        <h2>{review ? 'Did the fix work?' : 'Give your Pilot a question.'}</h2>
        <div role="group" aria-label={review ? 'Patch and results' : 'Workspace view'} className="selector">
          {views.map(([key, label, Symbol], index) => (
            <button key={key} type="button" aria-pressed={index === view} onClick={() => { setManual(true); select(index); }}>
              <Symbol size={18} />{label}
            </button>
          ))}
        </div>
        <p>{description}</p>
      </div>
      <figure ref={ref} data-step={view} data-playing={playing}>
        <div className="capture">
          {views.map(([file, label], index) => (
            <img key={file} aria-hidden={view !== index} width="1130" height="900" loading="lazy"
              src={`/desktop/${file}-${mode}.webp`} alt={`Nova desktop showing Kite in ${label}`} />
          ))}
          <span key={mode} className="pointer" aria-hidden="true" style={{ left: x + '%', top: y + '%' }}>
            <Cursor key={view} weight="fill" size={25} />
          </span>
        </div>
        <figcaption>{title}</figcaption>
        <div className="finding" key={view}><span />{finding}</div>
      </figure>
    </section>
  );
}

const jobs = ['Replay flight 42', 'Patch the reward', 'Verify 100 flights'];
const trace = [
  [Hash, 'Read #flight-lab', 'Maya / Count gentle contact only'],
  [Terminal, 'Look up the simulator docs', 'Firecrawl via MCP / Contact events'],
  [MagnifyingGlass, 'Search flight logs', '100 records / Flight 42 matched'],
  [Cube, 'Inspect the model', 'CAD via MCP / Landing gear'],
  [Terminal, 'Replay flight 42', 'No contact / Reward still rising'],
  [GitBranch, 'Open three threads', 'Replay saved / Patch in progress'],
] as const;

function Threads({ mode }: { mode: string }) {
  const { ref, step, playing } = useScene<HTMLElement>(trace.length, [2100, 1600, 1700, 3200, 1700, 3100], 5);
  const [Symbol, action, result] = trace[step];
  const model = useRef<HTMLVideoElement>(null);
  useEffect(() => {
    const video = model.current!;
    if (playing && step === 3) {
      video.currentTime = 0;
      void video.play().catch(() => { /* The gap measurement remains available. */ });
    }
    return () => video.pause();
  }, [step, playing]);
  return (
    <section className="chapter reverse" id="threads">
      <div className="narration">
        <span><GitBranch />03 / Pilot threads</span>
        <h2>Watch Atlas work.</h2>
        <p>Atlas reads Maya’s message, checks the landing gear and runs the simulator. Each job has its own thread. You can open one to see what Atlas found.</p>
        <ol className="jobs">
          {jobs.map((job, i) => (
            <li key={job} data-done={i === 0 && step >= 4} data-active={i === (step >= 4 ? 1 : 0)}>
              {i === 0 && step >= 4 ? <Check /> : <GitBranch />}
              <b>{job}</b>
              <small>{i === 0 ? (step < 4 ? 'Investigating' : 'Reproduced') : i === 1 && step >= 4 ? 'In progress' : 'Queued'}</small>
            </li>
          ))}
        </ol>
      </div>
      <figure ref={ref} className="tools" data-step={step} data-playing={playing}>
        <div className="instruction"><NavigationArrow weight="fill" />Atlas, test Maya’s landing rule.</div>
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
          <img loading="lazy" src={`/desktop/monitor-${mode}.webp`} width="1130" height="900" alt="Atlas tracks three jobs in Nova." />
          <div className="scope" aria-hidden="true">
            <video ref={model} muted playsInline preload="none" src="/desktop/inspection.mp4" />
            <svg viewBox="0 0 480 240" fill="none" stroke="currentColor">
              <path d="M272 152H383M371 152V205M170 205H383" stroke="var(--link)" strokeDasharray="3 3" />
              <text x="382" y="185" fill="var(--link)" stroke="none">40 cm</text>
            </svg>
            <div className="scanner" />
          </div>
          <div className="logs" aria-hidden="true">
            {Array.from({ length: 8 }, (_, i) => <code key={i}>F0{38 + i}　{(i * 23 + 48) % 100} cm　{(i * 3 + 8) / 10} m/s</code>)}
          </div>
        </div>
        <figcaption key={step}><Symbol /><div>{action}<code>{result}</code></div></figcaption>
      </figure>
    </section>
  );
}

const records = [
  ['Team chat', 'Maya’s speed limit'],
  ['Flight log', 'Flight 42'],
  ['Source code', 'reward.ts'],
];

function Brain() {
  const { ref, step, playing } = useScene<HTMLDivElement>(4, [900, 900, 900, 2600]);
  return (
    <section id="brain-v2" className="chapter">
      <div className="narration">
        <span><BrainIcon />04 / Brain</span>
        <h2>Come back tomorrow. Skip the recap.</h2>
        <p>Brain brings the chat, the failed flight and the code into your next session. If the file changed overnight, Nova tells you which finding to check again.</p>
        <Benchmark name="brain" />
      </div>
      <div className="memory" ref={ref} data-step={step} data-playing={playing}>
        <div className="question">Where did we leave off?</div>
        <svg viewBox="0 0 560 292" role="img" aria-label="Brain gathers three project records for a new session">
          <defs>
            <pattern id="bits" width="6" height="6" patternUnits="userSpaceOnUse">
              <rect width="3" height="3" fill="currentColor" opacity=".45" />
            </pattern>
          </defs>
          {records.map(([label, text], i) => (
            <g className="query" key={label} data-on={i <= step}>
              <text x="10" y={52 + 85 * i}>{label}</text>
              <text x="10" y={76 + 85 * i}>{text}</text>
              <path id={'stream' + i} d={`M209 ${62 + i * 85} C285 ${62 + i * 85} 284 147 367 147`} />
              <use href={'#stream' + i} />
            </g>
          ))}
          <g transform="translate(438 145)" stroke="currentColor" fill="var(--ground)">
            {[46, 0, -46].map((y, i) => (
              <g key={y} transform={'translate(0 ' + y + ')'}>
                <path d="M-76 -11v28a76 23 0 0 0 152 0v-28" />
                <path d="M-76 -11v28a76 23 0 0 0 152 0v-28" fill="url(#bits)" />
                <ellipse cy="-11" rx="76" ry="23" />
                <circle cx="48" cy="17" r="4" fill={i <= step ? 'var(--link)' : 'var(--ground)'} stroke="none" />
              </g>
            ))}
          </g>
        </svg>
        <output><Database />{['Reading the team chat', 'Finding the failed run', 'Checking the file', 'Replay flight 42. Check the new reward.'][step]}</output>
      </div>
    </section>
  );
}

function Parallax() {
  const { ref, step, playing } = useScene<HTMLDivElement>(3, [1350, 1650, 2900]);
  return (
    <section id="parallax" className="chapter reverse">
      <div className="narration">
        <span><GitBranch />05 / Parallax</span>
        <h2>Find the line that broke the landing.</h2>
        <p>Parallax tests groups of changes on the same flight. The hover comes back only when Kite gets points for being close to the pad.</p>
        <Benchmark name="parallax" />
      </div>
      <div ref={ref} className="traces drafting" data-playing={playing} data-step={step}>
        <code>Flight 42 / Same wind, same pad speed</code>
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
          <g opacity={step === 2 ? 1 : .2}>
            <path pathLength="1" key={step} className="trace" d="M66 40C160 40 184 120 268 130S354 190 430 190H488" stroke="var(--ok)" strokeWidth="3" fill="none" />
            <text x="488" y="218" textAnchor="end" fill="var(--ok)">Touchdown</text>
          </g>
        </svg>
        <div className="revisions" aria-hidden="true">
          {['Wind', 'Pad speed', 'Reward', 'Camera'].map((label, i) =>
            <span key={label} data-tested={step > 0} data-culprit={i === 2 && step > 0}>{label}</span>)}
        </div>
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
        <p>Project Kite is a simulated walkthrough. The comparisons use local Nova benchmarks.</p>
      </div>
      <section className="chapter briefing" id="brief">
        <div className="narration">
          <span><Drone />01 / Project Kite / Simulation</span>
          <h2>Teach a drone to land on a moving pad.</h2>
          <p>You ask Astra to train Kite in a simulator. The goal is a gentle landing. Instead, Kite learns to follow the pad without touching it.</p>
          <p>Watch flight 42. The gap never closes.</p>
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
