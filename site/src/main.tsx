import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { Desktop } from '@/landing/Desktop';

const root = createRoot(document.getElementById('root')!);
if (document.documentElement.hasAttribute('data-demo')) {
  // Keep existing links into the original interactive walkthrough working.
  import('@/landing/Landing').then(({ Landing }) => root.render(<StrictMode><Landing /></StrictMode>));
} else {
  root.render(<StrictMode><Desktop /></StrictMode>);
}
