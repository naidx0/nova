// Compact versions of the hexagon and block from the desktop Pilot roster.
export function PilotFace({ name = 'Atlas' }: { name?: 'Atlas' | 'Iris' }) {
  return (
    <svg viewBox="0 0 24 24" className="pilot-face" data-pilot={name} aria-hidden="true">
      <path fill="currentColor" d={name === 'Atlas'
        ? 'M10.7 1.8Q12 1 13.3 1.8L20.3 5.8Q21.6 6.6 21.6 8V16Q21.6 17.4 20.3 18.2L13.3 22.2Q12 23 10.7 22.2L3.7 18.2Q2.4 17.4 2.4 16V8Q2.4 6.6 3.7 5.8Z'
        : 'M6 1.6H18Q22.4 1.6 22.4 6V18Q22.4 22.4 18 22.4H6Q1.6 22.4 1.6 18V6Q1.6 1.6 6 1.6Z'} />
      <path d="M8.4 10.6v2.8M15.6 10.6v2.8" stroke="var(--ground)" strokeWidth="2.1" strokeLinecap="round" />
    </svg>
  );
}
