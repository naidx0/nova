import { useScene } from './motion';

const flights = [
  [200, 12, 'Drifts behind the pad'],
  [800, 36, 'Tracks the pad but hovers'],
  [1600, 72, 'Matches the pad’s speed'],
  [2400, 94, 'Touches down gently'],
] as const;

// Sample contours on a fixed character grid. The center lane stays clear for the flight path.
const terrain = Array.from({ length: 51 }, (_, y) =>
  Array.from({ length: 106 }, (_, x) => {
    const h = Math.sin(x / 9 + y / 8) + Math.cos(y / 7 - x / 11) + Math.sin(x / 5 - Math.cos(y / 3));
    return ':.+░▒▓'[Math.floor((h + 3) * 5) % 6];
  }).join(''),
);

export function Kite() {
  const { ref, step, playing } = useScene<HTMLDivElement>(flights.length, 2100);
  const [episode, rate, caption] = flights[step];
  return (
    <div ref={ref} className="rig" data-step={step} data-playing={playing}>
      <svg viewBox="0 0 640 408" role="img" aria-label="Kite approaches a moving landing pad in simulation">
        <defs>
          <linearGradient id="fade">
            {[0, .13, .36, .64, .87, 1].map((x, i) =>
              <stop key={x} offset={x} stopColor="white" stopOpacity={i % 3 === 1 ? .42 : 0} />)}
          </linearGradient>
          <mask id="banks"><rect width="640" height="408" fill="url(#fade)" /></mask>
          <pattern id="mesh" width="4" height="4" patternUnits="userSpaceOnUse">
            <rect width="4" height="4" fill="var(--ground)" />
            <rect width="2" height="2" fill="currentColor" />
          </pattern>
          <pattern id="road" width="44" height="44" patternUnits="userSpaceOnUse">
            <path d="M0 44V0H44" fill="none" stroke="var(--text3)" />
            <path d="M0 4V0H4" stroke="currentColor" />
          </pattern>
        </defs>
        <text mask="url(#banks)" fill="currentColor" fontSize="10" fontFamily="var(--mono)">
          {terrain.map((row, i) => <tspan key={i} x="0" y={8 * i}>{row}</tspan>)}
        </text>
        <g transform="matrix(1 .22 -1 .22 320 134)">
          <rect className="track" width="930" height="490" x="-180" y="-46" fill="url(#road)" />
          <path d="M-80 210H510" stroke="var(--link)" strokeWidth="3" strokeDasharray="16 10" />
          <g transform="translate(362 320)">
            <circle r="128" stroke="var(--link)" strokeWidth="4" fill="url(#mesh)" />
            <circle r="114" stroke="currentColor" strokeWidth="2" fill="var(--ground)" />
            <path d="M-40 -62V62M40 -62V62M-40 0H40" stroke="var(--link)" strokeWidth="18" />
          </g>
        </g>
        <g stroke="currentColor" strokeWidth="2" fill="var(--ground)" className="drone">
          {[-1, 1].map(side => (
            <g key={side} transform={'scale(' + side + ' 1)'}>
              {[-1, 1].map(depth => (
                <g key={depth} transform={'translate(' + (111 + depth * 21) + ' ' + depth * 30 + ')'}>
                  <path d={'M0 0L-110 ' + (-depth * 30) + 'v12L0 10Z'} fill="url(#mesh)" />
                  <path d="M-12 -10H12V9Q0 17 -12 9Z" />
                  <ellipse cy="-12" rx="58" ry="11" strokeDasharray="2 3" />
                  <g transform="translate(0 -12) scale(1 .19)">
                    <path className="rotor" d="M-56 0L-40 -9L56 0L40 9Z" fill="currentColor" />
                  </g>
                </g>
              ))}
              <path d="M27 14L48 53H23" strokeWidth="5" fill="none" />
            </g>
          ))}
          <path d="M-62 -6L-35 -26H35L62 -6L37 23H-37Z" fill="url(#mesh)" />
          <path d="M-62 -6L-29 -14H29L62 -6L31 7H-31Z" />
          <circle cy="16" r="15" /><circle cy="16" r="9" fill="var(--link)" />
        </g>
      </svg>
      <output>{caption}</output>
      <div className="telemetry"><code>Episode {episode}</code><code>{rate} / 100 landed</code></div>
      <div className="waffle" aria-hidden="true"><i style={{ width: rate + '%' }} /></div>
    </div>
  );
}
