import { StrictMode, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import '@/brand/brand.css';
import './pages.css';
import { wordmark } from '@/landing/Halftone';

export function Card({ wide = false, children }: { wide?: boolean; children: ReactNode }) {
  return (
    <main className="small">
      <div className="card" data-wide={wide || undefined}>
        <div className="card-top">
          <a href="/" className="lockup" aria-label="Nova">
            <span aria-hidden="true" />
            <svg viewBox="0 0 400 108" aria-hidden="true"><path d={wordmark} fillRule="evenodd" fill="currentColor" /></svg>
          </a>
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
