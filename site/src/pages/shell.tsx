import { StrictMode, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import '@/brand/brand.css';
import './pages.css';
import { Wordmark } from '@/brand/Wordmark';
import { useMode } from '@/brand/motion';

/** The small pages follow the system mode (the landing follows its own day). Set before the first paint by the page's inline script. */
export function Card({ pilot, wide = false, children }: { pilot: ReactNode; wide?: boolean; children: ReactNode }) {
  const dark = useMode() === 'dark';
  return (
    <main className="small">
      <div className="card" data-wide={wide || undefined}>
        <div className="card-top">
          <a href="/" aria-label="Nova, to the front page">
            <Wordmark ground={dark ? 'night' : 'paper'} width={104} />
          </a>
          {pilot}
        </div>
        {children}
      </div>
    </main>
  );
}

export function mount(page: ReactNode) {
  const follow = () => {
    document.documentElement.dataset.mode = window.matchMedia('(prefers-color-scheme: dark)').matches ? 'dark' : 'light';
  };
  follow();
  window.matchMedia('(prefers-color-scheme: dark)').addEventListener('change', follow);
  createRoot(document.getElementById('root')!).render(<StrictMode>{page}</StrictMode>);
}
