import '@/brand/brand.css';
import '@/app/app.css';
import { Suspense, lazy, useCallback, useState } from 'react';
import { usePageMode } from '@/app/mode';
import { Hello } from '@/hello/Hello';
import { Nav } from '@/meadow/Nav';

const Sections = lazy(() => import('./Rest').then((m) => ({ default: m.Sections })));
const Footer = lazy(() => import('./Rest').then((m) => ({ default: m.Footer })));

/**
 * trysequence.app. The page opens on a talk with Nova: answer its questions and the app builds itself
 * in a window over the sky. Under that, what a company of Pilots is made of: Pilots that talk to each
 * other, the plans and tools you already have, the brain, what stays yours, and how Nova differs.
 */
export function Landing() {
  const [mode, flip] = usePageMode();
  // The footer follows the sections in, so it never stands under the talk by itself.
  const [rest, setRest] = useState(false);
  const ready = useCallback(() => setRest(true), []);
  return (
    <div className="mw">
      <a className="skip btn btn-fill btn-sm" href="#company">
        Skip to the page
      </a>
      <Nav />
      <main>
        <Hello />
        <Suspense fallback={null}>
          <Sections onReady={ready} />
        </Suspense>
      </main>
      {rest && (
        <Suspense fallback={null}>
          <Footer dark={mode === 'dark'} onMode={flip} />
        </Suspense>
      )}
    </div>
  );
}
