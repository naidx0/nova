// Atlas and Iris use the diamond and shield profiles in the desktop roster.
export function PilotFace({ name = 'Atlas' }: { name?: 'Atlas' | 'Iris' }) {
  return (
    <svg viewBox="0 0 24 24" className="pilot-face" data-pilot={name} aria-hidden="true">
      <path fill="currentColor" d={name === 'Atlas'
        ? 'M10 1.8Q12 0 14 1.8L22.2 10Q24 12 22.2 14L14 22.2Q12 24 10 22.2L1.8 14Q0 12 1.8 10Z'
        : 'M2 6Q2 2 6 2H18Q22 2 22 6V14Q22 16 20 17.5L14 22Q12 23.5 10 22L4 17.5Q2 16 2 14Z'} />
      <path d="M9 11v2.4M15 11v2.4" stroke="var(--ink)" strokeWidth="1.8" strokeLinecap="round" />
    </svg>
  );
}
