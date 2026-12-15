import { useRef, useState } from 'react';
import { ArrowDownRight, Brain, Cpu, DesktopTower, GitFork, Plus } from '@phosphor-icons/react';
import { FlightPrint } from './Halftone';

const capabilities = [
  [Cpu, 'Coding agents', 'Use the subscriptions you already have.', '#plans'],
  [Brain, 'Brain', 'Carry decisions into the next thread.', '#brain-v2'],
  [GitFork, 'Parallax', 'Trace a failure to the change that caused it.', '#parallax'],
  [DesktopTower, 'Nova Connect', 'Run a task on a paired computer.', '#connect'],
] as const;

export function Overview({ dark }: { dark: boolean }) {
  const [expanded, toggle] = useState(false);
  const trigger = useRef<HTMLButtonElement>(null);
  return (
    <section id="project">
      <div className="introduction" data-expanded={expanded} onKeyDown={e => {
        if (e.key === 'Escape') { toggle(false); trigger.current?.focus(); }
      }}>
        <div className="statement">
          <div className="eyebrow">Introducing Nova</div>
          <h2>
            {'Trust Nova with your hardest engineering tasks.'.split(' ').map((word, i) =>
              <span key={word} className="read-word" style={{ animationRange: 'entry ' + (8 + i * 10) + '% entry ' + (34 + i * 10) + '%' }}>{word} </span>)}
            <br />
            <button type="button" ref={trigger} aria-label="Control" aria-controls="control-panel" aria-expanded={expanded}
              onClick={() => toggle(!expanded)}>Control<Plus /></button> the work from one place.
          </h2>
        </div>
        <div id="control-panel" hidden={!expanded}>
          {capabilities.map(([Icon, label, text, href]) =>
            <a key={href} href={href} onClick={() => toggle(false)}>
              <Icon /><strong>{label}</strong><ArrowDownRight /><span>{text}</span>
            </a>)}
        </div>
      </div>
      <div className="case-intro">
        <small>Project Kite / Simulated case study</small>
        <p>Watch an engineering team build a reinforcement learning environment for a drone.</p>
      </div>
      <FlightPrint dark={dark} />
    </section>
  );
}
