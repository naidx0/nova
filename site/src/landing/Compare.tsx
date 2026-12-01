import { useState } from 'react';
import './compare.css';
import { Icon } from '@/brand/Icon';
import { useInView, useMode } from '@/brand/motion';
import { Pilot } from '@/brand/Pilot';
import { INK, PAPER, SKY, SKY_DEEP } from '@/brand/pilots';

/**
 * Nova beside the four kinds of tool people already have, each with the products most people
 * mean by it. A mark is for the kind as a whole, as read in November 2026. The chart is marks, not
 * sentences; the sentence behind a line opens when its plus is pressed.
 */
export type Mark = 'yes' | 'part' | 'no';
const SAYS: Record<Mark, string> = { yes: 'Yes', part: 'In part', no: 'No' };

export const COLUMNS = [
  { key: 'chat', name: 'Chat apps', like: 'Slack, Teams, Discord' },
  { key: 'work', name: 'Team workspaces', like: 'Notion, Linear, ClickUp' },
  { key: 'bot', name: 'AI chatbots', like: 'ChatGPT, Claude, Gemini, Grok' },
  { key: 'agent', name: 'Coding agents', like: 'Claude Code, Codex, Cursor, Devin' },
  { key: 'nova', name: 'Nova', like: '' },
] as const;
type ColumnKey = (typeof COLUMNS)[number]['key'];

export const ROWS: ({ asks: string; more: string } & Record<ColumnKey, Mark>)[] = [
  { asks: 'People and AI in the same thread', chat: 'part', work: 'part', bot: 'part', agent: 'no', nova: 'yes', more: 'Elsewhere the assistant is a guest in the room. A Pilot is a member: it has a name, a job and a badge.' },
  { asks: 'AI that does the work on your computer', chat: 'no', work: 'no', bot: 'part', agent: 'yes', nova: 'yes', more: 'Pilots build, test, write and ship on your machine. A chatbot answers, and the doing stays with you.' },
  { asks: 'Agents that hand work to each other', chat: 'no', work: 'part', bot: 'no', agent: 'part', nova: 'yes', more: 'A coding agent can start helpers of its own kind, and a workspace can chain its own automations. Pilots on different tools pass work along in a thread you can read.' },
  { asks: 'Any subscription, side by side', chat: 'no', work: 'no', bot: 'no', agent: 'part', nova: 'yes', more: 'Seven coding tools today, each on the plan you already pay for. One Pilot on Codex, the next on Claude Code.' },
  { asks: 'A company brain that cites its sources', chat: 'part', work: 'part', bot: 'part', agent: 'no', nova: 'yes', more: 'Chat, documents, code and meetings in one search, by words and by meaning. Every answer names where it came from.' },
  { asks: 'What your company knows, kept on your disk', chat: 'no', work: 'no', bot: 'no', agent: 'part', nova: 'yes', more: 'The brain is one database file on your computer, and the search runs there too.' },
  { asks: 'One OK before anything leaves', chat: 'no', work: 'part', bot: 'part', agent: 'part', nova: 'yes', more: 'Whatever reaches the outside world waits for one approval, with your name and the time on it.' },
  { asks: 'A receipt for every run', chat: 'no', work: 'no', bot: 'no', agent: 'part', nova: 'yes', more: 'What was done, what was skipped, how long it took and what it cost, on one slip.' },
];

function Glyph({ mark }: { mark: Mark }) {
  return (
    <span className={`tick tick-${mark}`} role="img" aria-label={SAYS[mark]}>
      {mark === 'yes' && <Icon name="check" size={16} />}
    </span>
  );
}

export function Compare() {
  const dark = useMode() === 'dark';
  const [open, setOpen] = useState<string | null>(null);
  const [chart, seen] = useInView<HTMLDivElement>({ once: true, threshold: 0.25 });
  return (
    <section id="compare" className="mw-section compare" aria-labelledby="compare-h">
      <header className="mw-head">
        <h2 id="compare-h" className="t-headline">
          Side by side
        </h2>
      </header>

      <div className="cmp" role="table" aria-label="Nova beside chat apps, team workspaces, AI chatbots and coding agents" ref={chart} data-seen={seen}>
        <div className="cmp-row cmp-head" role="row">
          <span className="cmp-ask" role="columnheader" />
          {COLUMNS.map((c) => (
            <span key={c.key} className={`cmp-cell cmp-${c.key}`} role="columnheader">
              <span className="cmp-kind">
                {c.key === 'nova' && <Pilot who="nova" live size={28} color={dark ? SKY : SKY_DEEP} eyeColor={dark ? INK : PAPER} />}
                {c.name}
              </span>
              {c.like && <span className="cmp-like">{c.like}</span>}
            </span>
          ))}
        </div>
        {ROWS.map((r, i) => {
          const isOpen = open === r.asks;
          return (
            <div className="cmp-row" role="row" key={r.asks} data-open={isOpen} style={{ '--i': i } as React.CSSProperties}>
              <span className="cmp-ask" role="rowheader">
                <button type="button" className="cmp-toggle" aria-expanded={isOpen} aria-controls={`cmp-${i}`} onClick={() => setOpen(isOpen ? null : r.asks)}>
                  <span className="fold-plus" aria-hidden="true">
                    <Icon name="plus" size={18} />
                  </span>
                  {r.asks}
                </button>
                <span className="cmp-more" id={`cmp-${i}`} hidden={!isOpen}>
                  {r.more}
                </span>
              </span>
              {COLUMNS.map((c) => (
                <span key={c.key} className={`cmp-cell cmp-${c.key}`} role="cell">
                  <Glyph mark={r[c.key]} />
                </span>
              ))}
            </div>
          );
        })}
      </div>
    </section>
  );
}
