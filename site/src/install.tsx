import { useState } from 'react';
import { Pilot } from '@/brand/Pilot';
import { Card, mount } from '@/pages/shell';

/**
 * /install. The native app is still being built, so this page says so for each computer. It offers
 * no download and no command: nothing here may promise one until a build actually ships.
 */
const COMPUTERS = [
  { os: 'mac', label: 'macOS' },
  { os: 'win', label: 'Windows' },
  { os: 'linux', label: 'Linux' },
] as const;
type Os = (typeof COMPUTERS)[number]['os'];

function thisComputer(platform: string): Os {
  return /Win/i.test(platform) ? 'win' : /Mac|iPhone|iPad/i.test(platform) ? 'mac' : 'linux';
}

function Install() {
  const [os, setOs] = useState<Os>(() => thisComputer(navigator.platform || ''));
  const label = COMPUTERS.find((c) => c.os === os)!.label;
  return (
    <Card pilot={<Pilot who="shipper" mood="thinking" live />}>
      <h1>Nova is still being built.</h1>
      <p>It is becoming one native app for your computer. There is nothing to download yet, so this page tells you where each build stands.</p>
      <div className="segments" role="tablist" aria-label="Your computer" data-install>
        {COMPUTERS.map((c) => (
          <button key={c.os} type="button" role="tab" data-os={c.os} aria-selected={c.os === os} onClick={() => setOs(c.os)}>
            {c.label}
          </button>
        ))}
      </div>
      <p className="status" role="status">
        The {label} build is in progress.
      </p>
      <p className="fine">Have an invite link? Keep it. It opens Nova on the day the app is on your computer.</p>
      <a className="back" href="/">
        Back to the front page
      </a>
    </Card>
  );
}

mount(<Install />);
