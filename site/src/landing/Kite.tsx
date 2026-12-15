import { useEffect, useRef, useState } from 'react';

// Illustrative checkpoints from the Kite walkthrough, one per 100 episodes.
const distances = [0, 1.1, 1.7, 3.4, 3.1, 4.7, 5.6, 5.2, 6.3, 7.4, 7.1, 8.2, 8.7, 8.1, 9.3, 9.8, 10.4, 10.2, 11.1, 10.7, 11.5, 11.8, 12.1, 11.9, 12.4];
const joints = [[300, 166], [526, 166], [249, 203], [475, 203]];

function Joint({ radius }: { radius: number }) {
  return (
    <g>
      <circle r={radius} fill="var(--ground)" />
      <circle r={radius - 4} fill="url(#mesh)" />
      <circle r={radius / 2} fill="var(--ground)" />
      <circle r={3} fill="currentColor" />
    </g>
  );
}

// Each diagonal pair shares a stance phase. Solve two fixed-length links from hip to foot.
function pose(legs: SVGGElement[], hull: SVGGElement, cycle: number, skill: number) {
  const rise = Math.cos(2 * cycle) * (7 - 4 * skill) + (1 - skill) * 34;
  hull.setAttribute('transform', `translate(0 ${rise})`);
  legs.forEach((leg, i) => {
    const phase = cycle + (i === 0 || i === 3 ? 0 : Math.PI);
    const dx = Math.cos(phase) * (22 + 36 * skill);
    const dy = 172 - rise - Math.max(0, Math.sin(phase)) * (12 + 26 * skill);
    const reach = Math.hypot(dx, dy);
    const bend = Math.sqrt(110 ** 2 - (reach / 2) ** 2) / reach;
    const kneeX = dx / 2 - dy * bend;
    const kneeY = dy / 2 + dx * bend;
    const angle = (x: number, y: number) => Math.atan2(-x, y) * 180 / Math.PI;
    leg.setAttribute('transform', `translate(${joints[i][0]} ${joints[i][1] + rise})`);
    leg.children[0].setAttribute('transform', `translate(${kneeX} ${kneeY}) rotate(${angle(dx - kneeX, dy - kneeY)})`);
    leg.children[1].setAttribute('transform', `rotate(${angle(kneeX, kneeY)})`);
  });
}

function Leg() {
  return (
    <g className="kite-leg">
      <g>
        <path d="M-12 0H12L5 102H-5Z" fill="var(--ground)" />
        <path d="M-12 0L-5 102H0V0Z" fill="url(#mesh)" />
        <path d="M-5 18V64M6 8L3 89" />
        <circle cy="106" r="8" fill="currentColor" />
      </g>
      <g>
        <path d="M-25 2L-16 97L-10 110H10L17 91L26 2Z" fill="var(--ground)" />
        <path d="M-19 0L-12 88L-6 96H6L13 85L19 0Z" fill="url(#mesh)" />
        <path d="M-5 38V77M0 38V77M5 38V77" />
        <g transform="translate(0 110)"><Joint radius={15} /></g>
      </g>
      <Joint radius={29} />
    </g>
  );
}

export function Kite() {
  const drawing = useRef<SVGSVGElement>(null);
  const hull = useRef<SVGGElement>(null);
  const [episode, train] = useState(2400);
  const [paused, pause] = useState(false);
  const phase = useRef(0.7);
  const checkpoint = episode / 100;
  const distance = distances[checkpoint];

  useEffect(() => {
    const svg = drawing.current!;
    const body = hull.current!;
    const legs = Array.from(svg.querySelectorAll<SVGGElement>('.kite-leg'));
    const media = matchMedia('(prefers-reduced-motion: reduce)');
    let visible = false;
    let frame = 0;
    let last = 0;
    const render = (now: number) => {
      if (last) phase.current += Math.min(now - last, 50) * (0.002 + episode / 800000);
      last = now;
      pose(legs, body, phase.current, distance / 12.4);
      if (visible && !paused && !media.matches) frame = requestAnimationFrame(render);
    };
    const update = () => {
      cancelAnimationFrame(frame);
      last = 0;
      render(performance.now());
    };
    const observer = new IntersectionObserver(([entry]) => { visible = entry.isIntersecting; update(); });
    observer.observe(svg);
    media.addEventListener('change', update);
    update();
    return () => {
      observer.disconnect();
      media.removeEventListener('change', update);
      cancelAnimationFrame(frame);
    };
  }, [distance, paused]);

  return (
    <div className="rig">
      <svg viewBox="0 0 780 440" ref={drawing} role="img" aria-label="Kite, a four-legged robot with articulated hips and knees">
        <defs>
          <pattern id="mesh" width="4" height="4" patternUnits="userSpaceOnUse">
            <rect width="4" height="4" fill="var(--ground)" />
            <path d="M0 0h2v2H0zM2 2h2v2H2z" fill="currentColor" />
          </pattern>
          <pattern id="floor" width="84" height="28" patternUnits="userSpaceOnUse" patternTransform="skewX(-54)">
            <path d="M84 0H0V28" stroke="currentColor" fill="none" />
          </pattern>
        </defs>
        <g fill="none" stroke="currentColor" strokeWidth="1.5" strokeLinejoin="round">
          <path d="M0 300H780V428H0Z" fill="url(#floor)" stroke="none" opacity=".23" />
          <path d="M144 118H645M144 382H645M163 102V397M617 102V397" strokeDasharray="3 6" opacity=".38" />
          <path d="M160 121l6-6m-6 270 6-6m448 6 6-6m-6-258 6-6" />
          <g opacity=".6"><Leg /><Leg /></g>
          <g ref={hull}>
            <path d="M210 163L271 119H551L583 143V183L529 223H238L210 200Z" fill="var(--ground)" />
            <path d="M210 163L271 119H551L492 163Z" fill="url(#mesh)" />
            <path d="M492 163L551 119L583 143L522 187Z" fill="var(--grey)" />
            <path d="M522 187L583 143V183L529 223Z" fill="currentColor" />
            <path d="M536 189L571 164" stroke="var(--ground)" strokeWidth="4" />
            <path d="M210 163H492L522 187M294 163L352 119M414 163L474 119M290 204H430L411 220H307Z" />
            <path d="M292 175H425L436 195H282Z" fill="var(--grey)" />
            {Array.from({ length: 12 }, (_, i) => <path key={i} d={`M${311 + i * 6} 180l-4 10`} />)}
            <path d="M301 140L329 119H411L384 140Z" fill="var(--ground)" />
            <path d="M301 140V151H384V140M384 151L411 130V119" />
            <path d="M445 119V101L468 85H509V103L485 119Z" fill="var(--ground)" />
            <path d="M445 101H485L509 85M485 101V119" />
            <path d="M491 106L503 98" strokeWidth="5" />
          </g>
          <Leg /><Leg />
        </g>
      </svg>
      <div className="telemetry">
        <code aria-hidden="true">{distances.map((meters, i) => i > checkpoint ? ' ' : '▁▂▃▄▅▆▇█'[Math.round(meters / 12.4 * 7)]).join('')}</code>
        <output>Episode {episode.toLocaleString('en-US')} <b>{distance.toFixed(1)} m</b></output>
      </div>
      <div className="scrubber">
        <button type="button" onClick={() => pause(!paused)}>{paused ? 'Play' : 'Pause'}</button>
        <input type="range" aria-label="Training episode" min="0" max="2400" step="100" value={episode} aria-valuetext={`Episode ${episode}, ${distance.toFixed(1)} meters`}
          onChange={event => train(Number(event.target.value))} />
      </div>
    </div>
  );
}
