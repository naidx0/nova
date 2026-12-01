import { WORDMARK_LETTERS, WORDMARK_N, WORDMARK_VIEWBOX } from './logo.gen';
import { Pilot } from './Pilot';
import { INK, PAPER, SKY } from './pilots';

const [VX, VY, VW, VH] = WORDMARK_VIEWBOX;

type Ground = 'paper' | 'night' | 'sky';

/** The logo file for a ground, as it is. Eye colour is the file's: sky on paper and night, white on the sky plate. */
export function Wordmark({ ground, width }: { ground: Ground; width: number }) {
  return <img className="wordmark" src={`/brand/nova-wordmark-on-${ground}.svg`} alt="Nova" width={width} height={Math.round((width * VH) / VW)} />;
}

/**
 * The same logo, alive: the letters o, v and a are the logo file's own paths, and the n is the Nova
 * Pilot drawn by the engine in the box the file draws it in, so it blinks and looks at you. Used at
 * 40 px and up only; below that the file is shown still.
 */
export function LiveWordmark({ ground, className = '' }: { ground: Ground; className?: string }) {
  const letters = ground === 'night' ? '#f5f5f5' : INK;
  const eyes = ground === 'sky' ? PAPER : SKY;
  return (
    <span className={`wordmark-live ${className}`} role="img" aria-label="Nova" style={{ aspectRatio: `${VW} / ${VH}`, color: letters }}>
      <svg viewBox={WORDMARK_VIEWBOX.join(' ')} aria-hidden="true">
        {WORDMARK_LETTERS.map((l) => (
          <path key={l.transform} transform={l.transform} d={l.d} fill="currentColor" />
        ))}
      </svg>
      <Pilot
        who="nova"
        live
        color={letters}
        eyeColor={eyes}
        className="wordmark-n"
        style={{
          left: `${((WORDMARK_N.x - VX) / VW) * 100}%`,
          top: `${((WORDMARK_N.y - VY) / VH) * 100}%`,
          width: `${(WORDMARK_N.size / VW) * 100}%`,
        }}
      />
    </span>
  );
}
