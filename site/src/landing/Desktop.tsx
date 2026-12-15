import { useState } from 'react';
import { OrbitalField } from './OrbitalField';
import { Motion } from './motion';
import { Logo } from '@/brand/Logo';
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
        <Logo />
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
            <p>Start a project on your laptop. Put your agents to work on a remote machine and review every change in Nova.</p>
            <div className="actions">
              <a className="action primary" href="/install"><DownloadSimple size={18} />Download Nova</a>
              <a className="action" href="#project">See it in action<ArrowDown size={16} /></a>
            </div>
          </div>
          <div className="aperture" aria-hidden="true">
            <img src="/desktop/aperture.png" alt="" width="1000" height="1000" />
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
        <Motion.Provider value={moving}><Walkthrough mode={mode} /></Motion.Provider>
        <section className="closing">
          <h2>What will you build?</h2>
          <a className="action primary" href="/install"><DownloadSimple size={18} />Download Nova</a>
        </section>
      </main>
      <footer>
        <Logo />
        <a href="/join">Join with an invite</a>
        <a href="/install">Install</a>
        <a href={repo}>GitHub <ArrowUpRight size={16} /></a>
      </footer>
    </div>
  );
}
