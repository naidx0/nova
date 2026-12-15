import { Logo } from '@/brand/Logo';
import { Walkthrough } from './Walkthrough';
import { TOOLS } from './works-with';
import { usePageMode } from '@/app/mode';
import { Icon } from '@/brand/Icon';
import '@/brand/brand.css';
import './desktop.css';

const repo = 'https://github.com/naidx0/nova';

export function Desktop() {
  const [mode, flip] = usePageMode();
  const dark = mode === 'dark';

  return (
    <div id="top" className="desktop">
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
            <p>Run Claude Code and Codex side by side. Review changes and pick up where you left off on another computer.</p>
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
          <ul>{TOOLS.map(tool => <li key={tool.key}><span style={{ maskImage: `url(${tool.logo})` }} />{tool.name}</li>)}</ul>
        </section>
        <Walkthrough mode={mode} />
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
