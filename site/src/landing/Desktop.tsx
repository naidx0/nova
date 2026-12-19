import { useState } from 'react';
import { Signature } from './Halftone';
import { Term } from './Term';
import { OrbitalField } from './OrbitalField';
import { Motion } from './motion';
import { Walkthrough } from './Walkthrough';
import { TOOLS } from './works-with';
import { usePageMode } from '@/app/mode';
import { ArrowDown, ArrowUpRight, DownloadSimple, Moon, Pause, Play, Sun } from '@phosphor-icons/react';
import '@/brand/brand.css';
import './desktop.css';

const repo = 'https://github.com/naidx0/nova';

const providers = [
  ...TOOLS,
  { key: 'gemini', name: 'Gemini CLI', logo: '/logos/gemini.svg' },
  { key: 'kiro', name: 'Kiro', logo: '/logos/kiro.svg' },
];

export function Desktop() {
  const [mode, flip] = usePageMode();
  const [moving, setMoving] = useState(() => !matchMedia('(prefers-reduced-motion: reduce)').matches);
  const dark = mode === 'dark';

  return (
    <div id="top" className="desktop" data-moving={moving}>
      <button className="motion" type="button" aria-label={moving ? 'Pause motion' : 'Play motion'} onClick={() => setMoving(!moving)}>
        {moving ? <Pause weight="fill" size={16} /> : <Play weight="fill" size={16} />}
      </button>
      <header>
        <Signature mode={mode} moving={false} compact />
        <nav aria-label="Main">
          <a href="#project">Walkthrough</a>
          <a href="#connect">Connect</a>
          <a href={repo}>GitHub <ArrowUpRight size={16} /></a>
        </nav>
        <div className="utilities">
          <button type="button" onClick={flip} aria-label={dark ? 'Switch to light' : 'Switch to dark'}>
            {dark ? <Sun size={19} /> : <Moon size={19} />}
          </button>
          <a className="action" href="/install">Get Nova</a>
        </div>
      </header>
      <main>
        <section className="hero">
          <OrbitalField mode={mode} moving={moving} />
          <div className="pitch">
            <h1>One workspace.<br />Every agent.</h1>
            <p>Nova brings your team, coding agents and tools into one workspace. Plan in chat, run tasks across machines and review every change.</p>
            <div className="actions">
              <a className="action primary" href="/install"><DownloadSimple size={18} />Download Nova</a>
              <a className="action" href="#project">See it in action<ArrowDown size={16} /></a>
            </div>
          </div>
        </section>
        <section id="plans">
          <h2>Bring your own subscription.</h2>
          <div className="logos">
            {[false, true].map(copy => (
              <ul key={String(copy)} aria-hidden={copy}>{providers.map(tool => <li key={tool.key}><span style={{ maskImage: `url(${tool.logo})` }} />{tool.name}</li>)}</ul>
            ))}
          </div>
        </section>
        <Motion.Provider value={moving}><Walkthrough dark={dark} /></Motion.Provider>
        <section className="closing">
          <h2>Start building with Nova.</h2>
          <a className="license" href={repo + '/blob/main/LICENSE'}>Free and open source under MIT <ArrowUpRight /></a>
          <p>Connect your agents or add a ready-made team with <Term name="Pilot packs" />.</p>
          <a className="action primary" href="/install"><DownloadSimple size={18} />Download Nova</a>
        </section>
      </main>
      <footer>
        <Signature mode={mode} moving={moving} />
        <div className="index">
          <div>
            <strong>Workspace</strong>
            <a href="#workspace">Team chat</a>
            <a href="#research">Pilots</a>
            <a href="#brief">Coding threads</a>
            <a href="#brain-v2">Project memory</a>
            <a href="#parallax">Parallax</a>
            <a href="#connect">Nova Connect</a>
          </div>
          <div>
            <strong>Get started</strong>
            <a href="/install">Install Nova</a>
            <a href="/join">Join a team</a>
            <a href="#project">Project Kite</a>
            <a href={repo}>GitHub <ArrowUpRight size={14} /></a>
          </div>
          <p className="owners">Product names and logos belong to their owners.</p>
        </div>
      </footer>
    </div>
  );
}
