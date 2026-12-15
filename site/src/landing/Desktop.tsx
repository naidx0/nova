import { useState } from 'react';
import { Motion } from './motion';
import { Logo } from '@/brand/Logo';
import { Walkthrough } from './Walkthrough';
import { TOOLS } from './works-with';
import { usePageMode } from '@/app/mode';
import { Icon } from '@/brand/Icon';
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
        <svg viewBox="0 0 20 20" width="18" aria-hidden="true" fill="currentColor">
          <path d={moving ? 'M5 4h3v12H5zM12 4h3v12h-3z' : 'M5 3l12 7-12 7z'} />
        </svg>
      </button>
      <header>
        <Logo />
        <nav aria-label="Main">
          <a href="#project">Walkthrough</a>
          <a href="#connect">Connect</a>
          <a href={repo}>GitHub <Icon name="arrow-up" size={16} /></a>
        </nav>
        <div className="utilities">
          <button type="button" onClick={flip} aria-label={dark ? 'Switch to light' : 'Switch to dark'}>
            <Icon name={dark ? 'sun' : 'moon'} />
          </button>
          <a className="action" href="/install">Get Nova</a>
        </div>
      </header>
      <main>
        <section className="hero">
          <div>
            <h1>One workspace.<br />Every agent.</h1>
            <p>Start a project on your laptop. Put your agents to work on a remote machine and review every change in Nova.</p>
            <div className="actions">
              <a className="action primary" href="/install"><Icon name="download" />Download Nova</a>
              <a className="action" href="#project">See it in action<Icon name="arrow-up" size={16} /></a>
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
          <a className="action primary" href="/install"><Icon name="download" />Download Nova</a>
        </section>
      </main>
      <footer>
        <Logo />
        <a href="/join">Join with an invite</a>
        <a href="/install">Install</a>
        <a href={repo}>GitHub <Icon name="arrow-up" size={16} /></a>
      </footer>
    </div>
  );
}
