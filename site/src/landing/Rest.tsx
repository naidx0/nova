import { useEffect } from 'react';
import { Closing, Company, Yours } from '@/meadow/Meadow';
import { Brain } from '@/meadow/Brain';
import { Compare } from './Compare';

export { Footer } from '@/meadow/Meadow';

/**
 * Everything under the talk with Nova. It is fetched after the first screen is drawn, so a phone shows
 * Nova's question before it has read the rest. An address that names a section still lands on it.
 */
export function Sections({ onReady }: { onReady: () => void }) {
  useEffect(() => {
    onReady();
    const id = window.location.hash.slice(1);
    if (id && id !== 'top') document.getElementById(id)?.scrollIntoView();
  }, [onReady]);
  return (
    <>
      <Company />
      <Brain />
      <Yours />
      <Compare />
      <Closing />
    </>
  );
}
