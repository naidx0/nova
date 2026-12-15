import { useEffect, useId, useRef, useState } from 'react';
import { Brain, GitBranch, GitFork, MonitorPlay, Package, PlugsConnected } from '@phosphor-icons/react';
import { PilotFace } from './PilotFace';
import { tool } from './works-with';

const terms = {
  Codex: [tool('codex').logo, 'Use your existing Codex subscription. Add other supported coding agents to the same workspace.'],
  Preview: [MonitorPlay, 'Run a live preview beside the coding thread. Here the flight replay lets us check the result against the plan.'],
  Pilot: [PilotFace, 'An AI teammate you name and give a job. Atlas is the Pilot on the Kite project.'],
  'Pilot packs': [Package, 'The Engineering Pack includes Pilots for code review, release checks, on-call issues and architecture audits.'],
  MCP: [PlugsConnected, 'Model Context Protocol lets an agent use connected tools, like a search engine or a CAD viewer.'],
  threads: [GitBranch, 'Each thread keeps the messages, tool calls and results for one job together.'],
  Brain: [Brain, 'Nova’s project memory. It links decisions to files and checks so a new session can pick up the work.'],
  Parallax: [GitFork, 'Nova runs the same check on different groups of code changes to isolate the cause of a failure.'],
  'Nova Connect': ['/desktop/orbital-aperture.svg', 'Pair your computers to run a job on one machine and follow it from another.'],
} as const;

export function Term({ name }: { name: keyof typeof terms }) {
  const [Icon, detail] = terms[name];
  const id = useId();
  const wrap = useRef<HTMLSpanElement>(null);
  const [position, show] = useState<{ left: number; below: boolean }>();
  function open() {
    const box = wrap.current!.getBoundingClientRect();
    const width = Math.min(288, window.innerWidth - 32);
    const x = Math.max(16, Math.min(box.left + (box.width - width) / 2, window.innerWidth - width - 16));
    show({ left: x - box.left, below: box.top < 200 && window.innerHeight - box.bottom > box.top });
  }
  useEffect(() => {
    if (!position) return;
    const close = () => show(undefined);
    const outside = (e: PointerEvent) => { if (!wrap.current?.contains(e.target as Node)) close(); };
    const escape = (e: KeyboardEvent) => { if (e.key === 'Escape') close(); };
    document.addEventListener('pointerdown', outside);
    document.addEventListener('keydown', escape);
    window.addEventListener('resize', close);
    return () => {
      document.removeEventListener('pointerdown', outside);
      document.removeEventListener('keydown', escape);
      window.removeEventListener('resize', close);
    };
  }, [position]);
  const icon = <span className="term-icon" aria-hidden="true">{typeof Icon === 'string'
    ? <i className="mark" style={{ maskImage: 'url(' + Icon + ')' }} />
    : <Icon />}</span>;
  return (
    <span className="term" ref={wrap} onPointerEnter={e => { if (e.pointerType === 'mouse') open(); }}
      onPointerLeave={e => { if (e.pointerType === 'mouse' && !wrap.current?.contains(document.activeElement)) show(undefined); }}>
      <button type="button" aria-label={name} aria-describedby={id} onFocus={e => { if (e.target.matches(':focus-visible')) open(); }}
        onBlur={() => show(undefined)} onClick={e => { if (position && e.nativeEvent instanceof PointerEvent && e.nativeEvent.pointerType === 'touch') show(undefined); else open(); }}>
        {icon}{name}
      </button>
      <span className="glass-card" id={id} role="tooltip" hidden={!position} data-below={position?.below} style={{ left: position?.left }}><strong>{icon}{name}</strong>{detail}</span>
    </span>
  );
}
