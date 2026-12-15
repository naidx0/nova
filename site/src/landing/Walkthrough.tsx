import { Check, GitBranch, Play, ArrowRight } from '@phosphor-icons/react';
import { Benchmark } from './Benchmark';
import { useScene } from './motion';
import { Overview } from './Overview';
import { Briefing, Report, Research, Team } from './Conversation';
import { PilotFace } from './PilotFace';
import { Term } from './Term';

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
        <h2>Project memory keeps decisions in reach.</h2>
        <p><Term name="Brain" /> connects decisions across <Term name="threads" />, issues and Pilots. When we came back, Nova pulled up Maya’s rule, the failed flight and the file to check.</p>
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
        <output><PilotFace /><span className={step < 3 ? 'shimmer' : ''}>{['Reading Maya’s message…', 'Opening flight 42…', 'Checking reward.ts…', 'reward.ts changed. Recheck touchdown below 0.2 m/s.'][step]}</span></output>
      </div>
    </section>
  );
}

function Parallax() {
  const { ref, step, playing } = useScene<HTMLDivElement>(4, [950, 1150, 1100, 0], 3, .35, true);
  return (
    <section id="parallax" className="chapter">
      <div className="narration">
        <h2>Audit agent changes with Parallax.</h2>
        <p><Term name="Parallax" /> reruns a failing test on groups of Git changes to find which edit broke it. In <code>reward.ts</code>, Kite earned points for getting close. We changed the rule to require a gentle touchdown.</p>
        <Benchmark name="parallax" />
      </div>
      <div ref={ref} className="traces drafting" data-playing={playing} data-step={step}>
        <div className="revision-head">
          <GitBranch /><code>main</code><ArrowRight /><code>kite/flight</code>
          <span>4 changes</span>
        </div>
        <div className="revisions">
          {['Camera', 'Lights', 'Reward', 'Sensors'].map((label, i) => {
            const checked = step >= (i < 2 ? 1 : 2);
            return <span key={label} data-tested={checked} data-culprit={i === 2 && checked}>
              {label}<small className={!checked && playing ? 'shimmer' : ''}>{!checked ? 'Testing' : i === 2 ? 'Caused hover' : 'Clear'}</small>
            </span>;
          })}
        </div>
        <svg viewBox="0 0 510 245" role="img" aria-label="The original flight holds at 40 cm. With the patch, the same approach reaches the pad.">
          {[40, 130, 190].map((y, i) => <g key={y}>
            <path d={'M88 ' + y + 'H488'} stroke="var(--hair)" strokeDasharray="2 4" />
            <text x="76" y={y + 5} fill="var(--text2)" textAnchor="end">{[100, 40, 0][i]} cm</text>
          </g>)}
          <path d="M88 40C160 40 176 130 268 130H488" stroke="var(--bad)" strokeDasharray="5 5" strokeWidth="2" fill="none" />
          <circle cx="488" cy="130" r="4" fill="var(--bad)" />
          <text x="488" y="112" fill="var(--bad)" textAnchor="end">Before / 40 cm</text>
          {step >= 2 && <g>
            <path d="M268 64V197" stroke="var(--text3)" strokeDasharray="2 4" />
            <text x="280" y="75" fill="currentColor">reward.ts</text>
          </g>}
          <g opacity={step === 3 ? 1 : 0}>
            <path pathLength="1" key={step} className="trace" d="M88 40C160 40 184 120 268 130S354 190 430 190H488" stroke="var(--ok)" strokeWidth="3" fill="none" />
            <text x="488" y="218" textAnchor="end" fill="var(--ok)">After / 0 cm</text>
          </g>
        </svg>
        <output>{['Flight 42 stalled 40 cm above the pad.', 'Camera and lights passed the test.', 'The reward still rose without contact.', 'Flight 42 landed after the fix.'][step]}</output>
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
        <h2>Nova Connect keeps your work in sync.</h2>
        <p>With <Term name="Nova Connect" />, Maya started the build on the lab workstation and opened the same thread on her laptop to check the result.</p>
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
        <h2>Approve a build from your phone.</h2>
        <p>Try the mobile concept. Tap the notification to review the flight results and approve the build.</p>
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
      <Brain />
      <Parallax />
      <Report />
      <Connect />
      <Phone />
    </>
  );
}
