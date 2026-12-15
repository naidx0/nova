import { useScene } from './motion';

const approaches = [
  [100, 'Approach'],
  [65, 'Match pad speed'],
  [40, 'Hover'],
  [40, 'No contact'],
] as const;

// Isometric service blocks on the perimeter of the flight deck, snapped to a four-pixel grid.
function Block({ x, y, height }: { x: number; y: number; height: number }) {
  return (
    <g transform={'translate(' + x + ' ' + y + ')'} shapeRendering="crispEdges">
      <path d={'M-32 0L0 16L32 0v-' + height + 'l-32 -16l-32 16Z'} fill="var(--ground)" stroke="var(--text3)" />
      <path d={'M0 16L32 0v-' + height + 'l-32 16Z'} fill="url(#mesh)" />
      <g transform={'translate(0 ' + -height + ')'}>
        <path d="M-32 0L0 -16L32 0L0 16Z" fill="var(--wash)" stroke="var(--text3)" />
        <path d="M-12 0L0 -6L12 0L0 6Z" fill="var(--text3)" />
        {Array.from({ length: height / 8 - 1 }, (_, row) =>
          <path key={row} d={'M-27 ' + (row * 8 + 10) + 'l20 10'} stroke="var(--text3)" strokeWidth="3" strokeDasharray="4 3" />)}
      </g>
    </g>
  );
}

export function Kite() {
  const { ref, step, playing } = useScene<HTMLDivElement>(approaches.length, 1600);
  const [height, caption] = approaches[step];
  return (
    <div ref={ref} className="rig" data-step={step} data-playing={playing}>
      <svg viewBox="0 0 640 408" role="img" aria-label="Flight 42 stops 40 centimeters above the moving pad">
        <defs>
          <pattern id="mesh" width="4" height="4" patternUnits="userSpaceOnUse">
            <rect width="4" height="4" fill="var(--ground)" />
            <rect width="2" height="2" fill="currentColor" />
          </pattern>
          <pattern id="road" width="48" height="48" patternUnits="userSpaceOnUse">
            <path d="M0 48V0H48" fill="none" stroke="var(--text3)" />
            <path d="M0 6V0H6" stroke="currentColor" strokeWidth="2" />
          </pattern>
          <linearGradient id="deck-fade">
            <stop stopColor="white" stopOpacity="0" />
            <stop offset=".18" stopColor="white" />
            <stop offset=".82" stopColor="white" />
            <stop offset="1" stopColor="white" stopOpacity="0" />
          </linearGradient>
          <mask id="deck"><rect width="640" height="408" fill="url(#deck-fade)" /></mask>
        </defs>
        <g mask="url(#deck)">
          <g transform="matrix(1 .32 -1 .32 320 74)">
            <rect className="track" width="1152" height="912" x="-192" y="-144" fill="url(#road)" />
            <path d="M0 224H800M0 448H800" stroke="var(--text3)" strokeDasharray="16 10" />
            <path d="M0 336H800" stroke="var(--link)" strokeWidth="3" strokeDasharray="16 10" />
          </g>
          <g opacity=".68">
            {[[48,178,56],[112,210,40],[48,242,64],[112,274,24],[48,306,32],[176,372,32],
              [496,174,32],[560,142,64],[624,174,80],[560,206,32],[624,238,56],[592,350,24]].map(([x,y,h]) =>
              <Block key={x + '-' + y} x={x} y={y} height={h} />)}
          </g>
          <g transform="translate(348 300)" strokeLinejoin="round">
            <path d="M-150 0L0 48L150 0V12L0 60L-150 12Z" fill="url(#mesh)" stroke="currentColor" />
            <path d="M-150 0L0 -48L150 0L0 48Z" fill="var(--ground)" stroke="var(--text2)" strokeWidth="2" />
            <g transform="matrix(1 .32 -1 .32 0 0)">
              <circle r="89" fill="none" stroke="var(--link)" strokeWidth="4" strokeDasharray="125 15" />
              <path d="M-30 -44V44M30 -44V44M-30 0H30" stroke="var(--link)" strokeWidth="16" />
            </g>
          </g>
        </g>
        <path d="M520 300h12m-6 0V96m-6 0h12" stroke="var(--text3)" strokeDasharray="3 3" />
        <path d="M514 0H538" transform={'translate(0 ' + (300 - height * 2) + ')'} stroke="var(--link)" strokeWidth="3" />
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
      <div className="telemetry"><code>Flight 42</code><output>{caption}</output><code>{height} cm</code></div>
    </div>
  );
}
