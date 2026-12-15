import { Logo } from '@/brand/Logo';
import { useState } from 'react';
import { usePageMode } from '@/app/mode';
import { Icon } from '@/brand/Icon';
import '@/brand/brand.css';
import './desktop.css';

const repo = 'https://github.com/naidx0/nova';
const views = [
  ['thread', 'Threads', 'Follow a coding agent as it benchmarks a search index.'],
  ['changes', 'Changes', 'Review a file diff beside the conversation that produced it.'],
  ['overview', 'Overview', 'Check the branch, computer and changed files for this thread.'],
] as const;

export function Desktop() {
  const [mode, flip] = usePageMode();
  const [view, select] = useState(0);
  const [file, title, description] = views[view];
  const capture = `/desktop/${file}-${mode}.webp`;
  const dark = mode === 'dark';

  return (
    <div id="top" className="desktop">
      <header>
        <Logo />
        <nav aria-label="Main">
          <a href="#workspace">Workspace</a>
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
              <a className="action" href="#workspace">Explore workspace<Icon name="arrow-up" size={16} /></a>
            </div>
          </div>
          <div className="aperture" aria-hidden="true">
            <img src="/desktop/aperture.png" alt="" width="1000" height="1000" />
          </div>
        </section>
        <section id="workspace" aria-label="Desktop preview">
          <div className="selector">
            <h2>Inside Nova</h2>
            <div role="group" aria-label="Workspace view">
              {views.map(([key, label], index) => (
                <button key={key} type="button" aria-pressed={index === view} onClick={() => select(index)}>{label}</button>
              ))}
            </div>
          </div>
          <figure>
            <a href={capture} aria-label={`Open full-size ${title} preview`}>
              <img width="1890" height="1140" src={capture} alt={description} />
            </a>
            <figcaption aria-live="polite">{title}</figcaption>
          </figure>
          <p>{description}</p>
        </section>
        <section id="connect">
          <h2>Keep working across computers.</h2>
          <div>
            <p>Pair your computers with Nova Connect. Start a thread on your laptop, then hand it off to your desktop with its conversation intact.</p>
            <a className="action primary" href="/install">Get Nova<Icon name="arrow-right" /></a>
          </div>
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
