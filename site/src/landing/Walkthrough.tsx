import { Benchmark } from './Benchmark';
import { useState } from 'react';
import { Icon } from '@/brand/Icon';
import { Kite } from './Kite';

const views = [
  ['thread', 'Threads', 'Ask Astra to plot walking distance. The chart appears right in the conversation, beside the changes that produced it.'],
  ['changes', 'Changes', 'Inspect the patch beside the prompt. Kite now loses points when a planted foot slides, while a foot in the air can swing freely.'],
  ['overview', 'Overview', 'Check the branch, the computer running the task, and every file Astra touched without leaving the thread.'],
] as const;

function Workspace({ mode }: { mode: string }) {
  const [view, select] = useState(0);
  const [file, title, description] = views[view];
  return (
    <section className="chapter studio" aria-label="Desktop preview">
      <div className="narration">
        <code>kite/gait</code>
        <h2>See what changed.</h2>
        <div role="group" aria-label="Workspace view" className="selector">
          {views.map(([key, label], index) => (
            <button key={key} type="button" aria-pressed={index === view} onClick={() => select(index)}>{label}</button>
          ))}
        </div>
        <p aria-live="polite">{description}</p>
      </div>
      <figure data-view={file}>
        <img key={file} width="1695" height="1410" src={`/desktop/${file}-${mode}.webp`} alt={`Nova desktop showing Kite in ${title}`} />
        <figcaption>{title}</figcaption>
      </figure>
    </section>
  );
}

function Brain() {
  return (
    <section id="brain-v2" className="chapter reverse">
      <div className="narration">
        <span>Brain</span>
        <h2>Keep the reasoning with the code.</h2>
        <p>Kite used to slide across the floor for easy points. Brain links that observation to the reward function. When the code changes, Brain marks the note for review before the next handoff.</p>
        <Benchmark name="brain" />
      </div>
      <div className="memory drafting">
        <code>src/gait/reward.ts</code>
        <pre><code>{`function reward(step) {
  const slip = step.feet
    .filter(foot => foot.contact)
    .reduce((sum, foot) =>
      sum + foot.slip, 0)
  return step.progress - 0.2 * slip
}`}</code></pre>
        <div className="note">
          <Icon name="file-text" />
          <div><b>Project memory</b><p>Only count slip during ground contact. Otherwise the robot learns to shuffle.</p></div>
        </div>
      </div>
    </section>
  );
}

function Parallax() {
  const [fixed, fix] = useState(false);
  return (
    <section id="parallax" className="chapter">
      <div className="narration">
        <span>Parallax</span>
        <h2>Find the change that broke the walk.</h2>
        <p>One revision walks. The next skids. Parallax compares both runs and tests which change explains the difference. Save the failing case as a check for the next patch.</p>
        <button type="button" className="action" onClick={() => fix(!fixed)}>
          {fixed ? 'Reset comparison' : 'Replay with the fix'}<Icon name="arrow-right" />
        </button>
        <Benchmark name="parallax" />
      </div>
      <div className="traces drafting" data-fixed={fixed}>
        <code>tests/gait.test.ts</code>
        <svg viewBox="0 0 510 218" aria-label="Distance walked by two policies over the same course" role="img">
          {[28, 74, 120, 166].map(y => <path key={y} d={`M20 ${y}H485`} stroke="var(--border)" strokeDasharray="3 5" />)}
          <path d="M20 184L60 171L100 158L140 131L180 125L220 98L260 93L300 68L340 60L380 45L420 38L485 18" stroke="var(--text3)" strokeWidth="2" fill="none" />
          <g key={String(fixed)}>
            <path pathLength="1" className="trace" d={fixed ? 'M20 184L60 171L100 158L140 131L180 119L220 104L260 90L300 77L340 62L380 48L420 32L485 12' : 'M20 184L60 171L100 158L140 131L180 133L220 148L260 139L300 160L340 154L380 171L420 174L485 168'} stroke="currentColor" strokeWidth="3" fill="none" />
            <circle cx="485" cy={fixed ? 12 : 168} r="5" fill="currentColor" />
          </g>
          <path d="M140 36V193" stroke="currentColor" strokeDasharray="2 4" />
          <circle cx="140" cy="131" r="5" fill="var(--ground)" stroke="currentColor" strokeWidth="2" />
          <text x="150" y="48" fill="currentColor">First contact</text>
          <text x="20" y="16" fill="currentColor">Distance</text>
          <text x="20" y="212" fill="currentColor">Start</text>
          <text x="485" y="212" fill="currentColor" textAnchor="end">Finish</text>
        </svg>
        <output>{fixed ? 'Passed. Foot slip stays below the limit.' : 'Failed. The back feet slide on contact.'}</output>
      </div>
    </section>
  );
}

function Connect() {
  const [done, run] = useState(false);
  return (
    <section id="connect" className="chapter reverse">
      <div className="narration">
        <span>Nova Connect</span>
        <h2>Your computers, one workspace.</h2>
        <p>Write on your laptop. Send a check to a paired workstation and reconnect for the result. A warm worktree reuses compiled code so the check can finish sooner.</p>
        <button type="button" className="action" onClick={() => run(!done)}>
          {done ? 'Reset demo' : 'Send test to workstation'}<Icon name="arrow-right" />
        </button>
        <Benchmark name="worktree" />
      </div>
      <div className="network drafting" data-done={done}>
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
        <output>{done ? 'Gait check passed on the workstation.' : 'Two computers paired.'}</output>
      </div>
    </section>
  );
}

function Phone() {
  const [open, read] = useState(false);
  return (
    <section id="notify" className="chapter">
      <div className="narration">
        <span>Mobile concept</span>
        <h2>Know when it walks.</h2>
        <p>Imagine leaving the lab while the last run finishes. Your agent sends the result to your phone. Kite made it past the ten‑meter mark.</p>
        <button className="action" type="button" aria-pressed={open} onClick={() => read(!open)}>
          {open ? 'Show notification' : 'Read the update'}<Icon name="arrow-right" />
        </button>
      </div>
      <div className="phone-stage">
        <div className="phone" data-open={open}>
          <div className="screen">
            <div className="island" />
            <div className="time">9:41</div>
            <div className="alert" aria-live="polite">
              <img src="/desktop/icon-32.png" width="32" height="32" alt="Nova" />
              <div><b>Kite</b><small>now</small><br />{open ? '12.4 meters in 2,400 episodes. No falls. The gait check passed on the workstation.' : 'Kite walked 12.4 meters. Run complete.'}</div>
            </div>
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
          <h2>Teach a robot to walk.</h2>
          <p>In Nova, ask GPT‑6.3 Astra to build a four-legged robot and train it with reinforcement learning. The goal is ten meters without a fall.</p>
          <p>Scrub through the training episodes to see how its stride changes.</p>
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
