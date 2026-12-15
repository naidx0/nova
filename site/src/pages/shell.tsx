import { StrictMode, type ReactNode } from 'react';
import { createRoot } from 'react-dom/client';
import '@/brand/brand.css';
import './pages.css';
import { Logo } from '@/brand/Logo';

export function Card({ wide = false, children }: { wide?: boolean; children: ReactNode }) {
  return (
    <main className="small">
      <div className="card" data-wide={wide || undefined}>
        <div className="card-top">
          <Logo />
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
