import { useEffect, useRef, useState } from 'react';
import { Icon } from '@/brand/Icon';
import { Pilot } from '@/brand/Pilot';
import { Card, mount } from '@/pages/shell';

/**
 * /install: Get Nova. The visitor's own computer comes first, the other one tap away. Each has one line
 * to paste, copied with one press, and the .zip for anyone who would rather not use a terminal. Every
 * address is on the public repository, naidx0/nova, where the releases are published.
 */
const REPO = 'https://github.com/naidx0/nova';
const LATEST = `${REPO}/releases/latest`;

const COMPUTERS = [
  {
    os: 'mac',
    label: 'Mac',
    shell: 'Terminal',
    command: `curl -fsSL ${LATEST}/download/install.sh | sh`,
    zip: `${LATEST}/download/Nova-aarch64-apple-darwin.zip`,
    needs: 'Apple silicon (M1 or later)',
  },
  {
    os: 'win',
    label: 'Windows',
    shell: 'PowerShell',
    command: `irm ${LATEST}/download/install.ps1 | iex`,
    zip: `${LATEST}/download/Nova-x86_64-pc-windows-msvc.zip`,
    needs: 'Windows 10 or 11, x64',
  },
] as const;
type Os = (typeof COMPUTERS)[number]['os'];

/** Which computer this is, from the browser's own description of itself. A phone or Linux gets the Mac first and a line saying where Nova runs. */
function thisComputer(ua: string): { os: Os; elsewhere: boolean } {
  if (/iPhone|iPad|iPod|Android|Mobile/i.test(ua)) return { os: 'mac', elsewhere: true };
  if (/Windows/i.test(ua)) return { os: 'win', elsewhere: false };
  if (/Mac/i.test(ua)) return { os: 'mac', elsewhere: false };
  return { os: 'mac', elsewhere: true };
}

function Install() {
  const [here] = useState(() => thisComputer(navigator.userAgent || ''));
  const [os, setOs] = useState<Os>(here.os);
  const [copied, setCopied] = useState(false);
  const timer = useRef(0);
  useEffect(() => () => window.clearTimeout(timer.current), []);
  const order = here.os === 'win' ? [...COMPUTERS].reverse() : COMPUTERS;
  const c = COMPUTERS.find((x) => x.os === os)!;

  const copy = async () => {
    try {
      await navigator.clipboard.writeText(c.command);
    } catch {
      // Without the clipboard (an old browser, a page not served securely), select the line so a copy is one key away.
      const range = document.createRange();
      range.selectNodeContents(document.getElementById('command')!);
      window.getSelection()?.removeAllRanges();
      window.getSelection()?.addRange(range);
      document.execCommand?.('copy');
    }
    setCopied(true);
    window.clearTimeout(timer.current);
    timer.current = window.setTimeout(() => setCopied(false), 1600);
  };

  return (
    <Card wide pilot={<Pilot who="shipper" mood={copied ? 'happy' : 'idle'} live />}>
      <h1>Get Nova.</h1>
      {here.elsewhere && (
        <p id="elsewhere" className="status">
          Nova runs on a Mac or a Windows PC.
        </p>
      )}
      <div className="segments" role="tablist" aria-label="Your computer" data-install>
        {order.map((x) => (
          <button
            key={x.os}
            type="button"
            role="tab"
            data-os={x.os}
            aria-selected={x.os === os}
            onClick={() => {
              setOs(x.os);
              setCopied(false);
            }}
          >
            {x.label}
          </button>
        ))}
      </div>
      <div className="get" role="tabpanel" data-os={os}>
        <p id="shell">Open {c.shell} and paste:</p>
        <div className="command">
          <code id="command">{c.command}</code>
          <button id="copy" type="button" className="btn btn-fill btn-sm" onClick={copy} aria-label={copied ? 'Copied' : 'Copy the command'}>
            <Icon name={copied ? 'check' : 'copy'} size={16} />
            <span aria-live="polite">{copied ? 'Copied' : 'Copy'}</span>
          </button>
        </div>
        <p className="fine" id="needs">
          {c.needs}
        </p>
      </div>
      <div className="get-zip">
        <a id="zip" className="btn btn-line btn-sm" href={c.zip}>
          <Icon name="download" size={16} />
          Download the .zip
        </a>
        <p className="fine">Not signed yet, so the first open asks once.</p>
      </div>
      <nav className="get-links" aria-label="Nova on GitHub">
        <a id="repo" href={REPO}>
          <span className="gh-mark" aria-hidden="true" />
          GitHub
        </a>
        <a id="notes" href={LATEST}>
          Release notes
        </a>
        <a id="guide" href={`${REPO}/blob/main/docs/INSTALL.md`}>
          Install guide
        </a>
      </nav>
    </Card>
  );
}

mount(<Install />);
