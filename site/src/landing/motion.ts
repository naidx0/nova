import { createContext, useContext, useEffect, useRef, useState } from 'react';

export const Motion = createContext(true);

export function useScene<T extends HTMLElement>(count: number, delay = 3000, still = count - 1) {
  const ref = useRef<T>(null);
  const [visible, show] = useState(false);
  const enabled = useContext(Motion);
  const [step, select] = useState(enabled ? 0 : still);
  const playing = visible && enabled;
  useEffect(() => {
    const observer = new IntersectionObserver(([entry]) => show(entry.intersectionRatio >= .35), { threshold: .35 });
    observer.observe(ref.current!);
    return () => observer.disconnect();
  }, []);
  useEffect(() => {
    if (!playing) return;
    const timer = window.setTimeout(() => select((step + 1) % count), delay);
    return () => window.clearTimeout(timer);
  }, [playing, step, count, delay]);
  return { ref, step, select, playing };
}
