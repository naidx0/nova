import { useSyncExternalStore } from 'react';

type Mode = 'light' | 'dark';

/**
 * The page's mode: the system's, until the person chooses. It is written on <html data-mode>, where
 * the brand tokens read it. `?mode=dark` or `?mode=light` in the address pins it (for a screenshot).
 *
 * There is one mode for the whole page, kept here, not one per component: the greeting, the app
 * window and the footer each have a switch, and every part must follow whichever was pressed.
 */
let mode: Mode = 'light';
let chosen = false;
let started = false;
const listeners = new Set<() => void>();

function set(next: Mode) {
  mode = next;
  document.documentElement.dataset.mode = next;
  listeners.forEach((l) => l());
}

function start() {
  if (started) return;
  started = true;
  const asked = new URLSearchParams(window.location.search).get('mode');
  chosen = asked === 'dark' || asked === 'light';
  const mq = window.matchMedia('(prefers-color-scheme: dark)');
  set(chosen ? (asked as Mode) : mq.matches ? 'dark' : 'light');
  mq.addEventListener('change', () => {
    if (!chosen) set(mq.matches ? 'dark' : 'light');
  });
}

function subscribe(l: () => void) {
  start();
  listeners.add(l);
  return () => listeners.delete(l);
}

function read(): Mode {
  start();
  return mode;
}

/** The person chose: the page keeps their choice and stops following the system. */
function flip() {
  chosen = true;
  set(mode === 'dark' ? 'light' : 'dark');
}

export function usePageMode(): [Mode, () => void] {
  return [useSyncExternalStore(subscribe, read, () => 'light' as Mode), flip];
}
