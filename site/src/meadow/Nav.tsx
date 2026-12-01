import { useEffect, useState } from 'react';
import './meadow.css';
import { Pilot } from '@/brand/Pilot';
import { INK, PAPER, SKY } from '@/brand/pilots';
import { useMode } from '@/brand/motion';

/**
 * The top bar. Its mark is the n by itself, in ink by day and in paper by night: the word nova is said once,
 * in the greeting. Once the page moves under the bar, what passes behind is blurred: no band of colour and no shadow.
 */
export function Nav() {
  const [stuck, setStuck] = useState(false);
  const dark = useMode() === 'dark';
  useEffect(() => {
    const on = () => setStuck(window.scrollY > 24);
    on();
    window.addEventListener('scroll', on, { passive: true });
    return () => window.removeEventListener('scroll', on);
  }, []);
  return (
    <header className="mw-nav" data-stuck={stuck}>
      <a className="mw-nav-brand" href="#top" aria-label="Nova: start over, at the top" onClick={() => window.dispatchEvent(new Event('nova:restart'))}>
        <Pilot who="nova" live color={dark ? '#f5f5f5' : INK} eyeColor={dark ? SKY : PAPER} size={44} />
      </a>
      <nav className="mw-nav-links" aria-label="On this page">
        <a href="#company">Pilots</a>
        <a href="#brain">Brain</a>
        <a href="#compare">Compare</a>
      </nav>
      <div className="mw-nav-end">
        <a className="mw-nav-gh" href="https://github.com/naidx0/nova" aria-label="Nova on GitHub">
          <span className="gh-mark" aria-hidden="true" />
        </a>
        <a className="btn btn-line btn-sm mw-nav-join" href="/install">
          Join a team
        </a>
        <a className="btn btn-fill btn-sm" href="/install">
          Get Nova
        </a>
      </div>
    </header>
  );
}
