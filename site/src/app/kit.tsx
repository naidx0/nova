import type { CSSProperties, ReactNode } from 'react';
import type { AvatarMotion } from 'open-bot-avatar';
import './app.css';
import { Icon, type IconName } from '@/brand/Icon';
import { Pilot } from '@/brand/Pilot';
import { GRAPHITE, PAPER, SKY, SKY_DEEP, pilot, type PilotKey } from '@/brand/pilots';
import { useMode } from '@/brand/motion';

/**
 * A Pilot's face where the product shows it. A paper-coloured Pilot is recoloured on a light ground
 * and an ink-coloured one on a dark ground, so the shape always reads (BRAND.md, rule 7). Nova's sky is
 * 1.9 to 1 on paper (rule 2), so on light it wears deep sky with paper eyes, as links do.
 */
export function Face({ who, size, mood = 'idle', live = false, className }: { who: PilotKey; size?: number; mood?: AvatarMotion; live?: boolean; className?: string }) {
  const dark = useMode() === 'dark';
  return <Pilot who={who} size={size} mood={mood} live={live} {...wearOn(who, dark)} className={className} />;
}

/** The colour a Pilot wears on the page's ground: its own, unless that would not read there. */
export function wearOn(who: PilotKey, dark: boolean): { color?: string; eyeColor?: string } {
  const spec = pilot(who);
  if (!dark && spec.hex === SKY) return { color: SKY_DEEP, eyeColor: PAPER };
  if (!dark && spec.ground === 'ink') return { color: GRAPHITE };
  if (dark && spec.hex === '#141414') return { color: PAPER };
  return {};
}

/**
 * Another company's mark, drawn as one flat shape: the file is the mask and the page fills it
 * (`--logo-fill`: sky to deep sky by day, sky to peach by night), so it stays a crisp vector.
 */
export function Brand({ src, size = 24, label }: { src: string; size?: number; label?: string }) {
  return <span className="nv-brand" role={label ? 'img' : undefined} aria-label={label} aria-hidden={label ? undefined : true} style={{ width: size, height: size, '--logo': `url(${src})` } as CSSProperties} />;
}

/** A person: a flat circle with their first letter. */
export function Person({ name, hex, size = 24 }: { name: string; hex: string; size?: number }) {
  const ink = hex === '#e4d5b0' || hex === '#7cc4ff';
  return (
    <span className="nv-person" data-ink={ink} aria-hidden="true" style={{ background: hex, width: size, height: size, fontSize: Math.round(size * 0.46) }}>
      {name[0]}
    </span>
  );
}

/** A name called with @, as it lands in the line: the real face, then the name. */
export function Mention({ who }: { who: PilotKey }) {
  return (
    <span className="nv-mention">
      <Face who={who} size={16} />
      {pilot(who).name}
    </span>
  );
}

/** One line for one run: it shimmers while the run is live and says how long it took after. */
export function WorkingLine({ live, children }: { live: boolean; children: ReactNode }) {
  return (
    <p className="nv-work">
      <Icon name="chevron-right" size={14} />
      <span className={live ? 'shimmer' : undefined}>{children}</span>
    </p>
  );
}

/** The two pill eyes, blinking: Nova is about to say something. */
export function Eyes() {
  return (
    <span className="nv-eyes" role="status" aria-label="Nova is typing">
      <i />
      <i />
    </span>
  );
}

/** A sidebar row for a chat, a channel or a place: an icon, then its name. */
export function Row({ icon, children, on, wait, onClick }: { icon: IconName; children: ReactNode; on?: boolean; wait?: boolean; onClick?: () => void }) {
  const inner = (
    <>
      <Icon name={icon} size={18} />
      <span>{children}</span>
      {wait && <i className="dot" />}
    </>
  );
  return onClick ? (
    <button type="button" className="nv-row" data-on={on} onClick={onClick}>
      {inner}
    </button>
  ) : (
    <div className="nv-row" data-on={on}>
      {inner}
    </div>
  );
}

/** A Pilot's row: bigger than a thread's, with its face and its last line. */
export function PilotRow({ who, last, on, wait, mood, live, onClick }: { who: PilotKey; last: string; on?: boolean; wait?: boolean; mood?: AvatarMotion; live?: boolean; onClick?: () => void }) {
  const inner = (
    <>
      <Face who={who} mood={mood} live={live} />
      <span className="nv-two">
        <b>{pilot(who).name}</b>
        <span>{last}</span>
      </span>
      {wait && <i className="dot" />}
    </>
  );
  return onClick ? (
    <button type="button" className="nv-prow" data-on={on} onClick={onClick}>
      {inner}
    </button>
  ) : (
    <div className="nv-prow" data-on={on}>
      {inner}
    </div>
  );
}

/** A coding thread's row: its title, then its branch and where it stands. */
export function CodeRow({ icon = 'laptop', title, branch, counts, wait }: { icon?: IconName; title: string; branch: string; counts?: string; wait?: boolean }) {
  return (
    <div className="nv-crow">
      <Icon name={icon} size={18} />
      <span className="nv-two">
        <b>{title}</b>
        <span>
          {branch}
          {counts && (
            <>
              , <i>{counts}</i>
            </>
          )}
        </span>
      </span>
      {wait && <i className="dot" />}
    </div>
  );
}

/** The composer, as a picture of itself: where it is shown but not typed in. */
export function ComposerStill({ placeholder }: { placeholder: string }) {
  return (
    <div className="nv-composer" aria-hidden="true">
      <span className="nv-round">
        <Icon name="plus" size={20} />
      </span>
      <span className="nv-ph">{placeholder}</span>
      <span className="nv-round">
        <Icon name="mic" size={20} />
      </span>
      <span className="nv-round nv-send">
        <Icon name="arrow-up" size={20} />
      </span>
    </div>
  );
}
