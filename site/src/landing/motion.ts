import { createContext, useContext, useEffect, useRef, useState } from 'react';

export const Motion = createContext(true);

export function useVisible<T extends HTMLElement>(threshold: number) {
  const ref = useRef<T>(null);
  const [visible, show] = useState(false);
  useEffect(() => {
    const observer = new IntersectionObserver(([entry]) => show(entry.intersectionRatio >= threshold), { threshold });
    observer.observe(ref.current!);
    return () => observer.disconnect();
  }, [threshold]);
  return [ref, visible] as const;
}

export function useScene<T extends HTMLElement>(count: number, delay: number | number[] = 3000, still = count - 1, threshold = .35, once = false) {
  const [ref, visible] = useVisible<T>(threshold);
  const enabled = useContext(Motion);
  const [step, select] = useState(enabled ? 0 : still);
  const playing = visible && enabled;
  const duration = typeof delay === 'number' ? delay : delay[step];
  useEffect(() => {
    if (once && !visible && enabled) select(0);
    if (!playing || (once && step === count - 1)) return;
    const timer = window.setTimeout(() => select((step + 1) % count), duration);
    return () => window.clearTimeout(timer);
  }, [playing, step, count, duration, once, visible, enabled]);
  return { ref, step, select, playing };
}
