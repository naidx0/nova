import { useState } from 'react';
import type { AvatarMotion } from 'open-bot-avatar';
import { Icon, type IconName } from '@/brand/Icon';
import { Wordmark } from '@/brand/Wordmark';
import { Pilot } from '@/brand/Pilot';
import { useMode } from '@/brand/motion';
import { PAPER, PILOTS, SILHOUETTE, type PilotKey } from '@/brand/pilots';
import { wearOn } from '@/app/kit';
import { Plate } from '@/sky/Plate';
import { DevicesCard, DialCard, PlugsCard, TalkCard } from './Cards';

/**
 * What the front page says under the talk with Nova (the top bar is `Nav.tsx`): the section openings, the four cards
 * (`Cards.tsx`), what stays on your side, the close and the footer. The brain is in `Brain.tsx`. The
 * hills are cut from the book's own sky, by day in light and by night in dark.
 */

/** A section's opening: a headline on the left, and one sentence on the right when it adds something. */
export function Head({ id, title, children }: { id: string; title: React.ReactNode; children?: React.ReactNode }) {
  return (
    <header className="mw-head">
      <h2 id={id} className="t-headline">
        {title}
      </h2>
      {children && <p className="t-lead">{children}</p>}
    </header>
  );
}

/* ---------- The company: four cards ---------- */

export function Company() {
  return (
    <section id="company" className="mw-section" aria-labelledby="company-h">
      <Head
        id="company-h"
        title={
          <>
            A company
            <br />
            you can talk to
          </>
        }
      >
        Pilots talk to each other, run on the plans you already pay for, and work inside the tools you already use.
      </Head>
      <div className="mw-bento">
        <DialCard />
        <TalkCard />
        <PlugsCard />
        <DevicesCard />
      </div>
    </section>
  );
}

/* ---------- What stays on your side ---------- */

const YOURS: { icon: IconName; says: string; more: string }[] = [
  { icon: 'key', says: 'Your own sign-in', more: 'Pilots run on the plans you sign in to yourself.' },
  { icon: 'laptop', says: 'On your computer', more: 'Pilots work on your machine, next to your files. The brain is one file on your disk.' },
  { icon: 'lock', says: 'Sealed end to end', more: 'What travels between your devices is sealed before it leaves.' },
  { icon: 'users', says: 'One click to join', more: 'Send a link. A teammate is in, and their Pilots can talk to yours.' },
];

/** Four promises, the same for one person and for a company. */
export function Yours() {
  return (
    <section id='yours' className='mw-section' aria-labelledby='yours-h'>
      <Head
        id='yours-h'
        title={
          <>
            What is yours
            <br />
            stays yours
          </>
        }
      />
      <ul className='mw-yours'>
        {YOURS.map((y) => (
          <li key={y.says}>
            <span className='mw-yours-icon'>
              <Icon name={y.icon} size={24} />
            </span>
            <b>{y.says}</b>
            <span>{y.more}</span>
          </li>
        ))}
      </ul>
    </section>
  );
}

/* ---------- The end the same hills, and the company waits to be hired ---------- */

/** Six of the company, one of each kind of work: few enough to take in at a glance. */
const RECRUITS: PilotKey[] = ['nova', 'scout', 'maker', 'writer', 'shipper', 'messenger'];

/** Six stand on the hills in grey. Pressing one hires it: it takes its colour, wakes, and says what it does. */
export function Closing() {
  const dark = useMode() === 'dark';
  const [hired, setHired] = useState<PilotKey[]>([]);
  const last = hired.length ? PILOTS.find((p) => p.key === hired[hired.length - 1])! : null;
  const toggle = (k: PilotKey) => setHired((h) => (h.includes(k) ? h.filter((x) => x !== k) : [...h, k]));
  return (
    <section className='mw-closing' aria-labelledby='closing-h'>
      <Plate live layers='both' shift={-0.16} ridges={{ count: 4, top: 0.5, bottom: 0.12, scale: 0.8, seed: 31, ground: true }} />
      <div className='mw-closing-words'>
        <h2 id='closing-h' className='t-display'>
          Hire your first Pilot.
        </h2>
        <a className='btn btn-fill btn-lg' href='/install'>
          Get Nova
        </a>
      </div>
      <div className='mw-recruit'>
        <p className='mw-recruit-says' aria-live='polite'>
          <span className='mw-swap' key={last?.key ?? 'none'}>
            {last && (
              <>
                <b>{last.name}</b> {last.does}
              </>
            )}
          </span>
        </p>
        <ul className='mw-recruit-row'>
          {RECRUITS.map((k, i) => {
            const p = PILOTS.find((x) => x.key === k)!;
            const on = hired.includes(k);
            const mood: AvatarMotion = on ? (k === last?.key ? 'happy' : 'idle') : 'idle';
            return (
              <li key={k} style={{ '--i': i } as React.CSSProperties}>
                <button type='button' aria-pressed={on} aria-label={`${on ? 'Let go' : 'Hire'} ${p.name}, ${p.job}`} onClick={() => toggle(k)}>
                  <Pilot who={k} live={on} mood={mood} {...(on ? wearOn(k, dark) : { color: dark ? '#525252' : SILHOUETTE, eyeColor: dark ? '#121212' : PAPER })} />
                  <span>{p.name}</span>
                </button>
              </li>
            );
          })}
        </ul>
      </div>
    </section>
  );
}

export function Footer({ dark, onMode }: { dark: boolean; onMode: () => void }) {
  return (
    <footer className='mw-footer'>
      <div className='mw-footer-in'>
        <a href='#top' className='mw-footer-word' aria-label='Nova, back to the top'>
          <Wordmark ground={dark ? 'night' : 'paper'} width={280} />
        </a>
        <nav className='mw-footer-links' aria-label='Site'>
          <a href='/install'>Install</a>
          <a href='/join'>Join with an invite</a>
          <a href='https://github.com/naidx0/nova' className='mw-footer-gh'>
            <span className='gh-mark' aria-hidden='true' />
            GitHub
          </a>
          <button type='button' className='nv-tool' onClick={onMode} aria-label={dark ? 'Switch to light' : 'Switch to dark'}>
            <Icon name={dark ? 'sun' : 'moon'} size={18} />
          </button>
        </nav>
        <p className='mw-footer-small'>Sequence Nova. Other names and logos belong to their owners.</p>
      </div>
    </footer>
  );
}
