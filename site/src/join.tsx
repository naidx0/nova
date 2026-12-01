import { useEffect, useRef, useState } from 'react';
import { Icon } from '@/brand/Icon';
import { Pilot } from '@/brand/Pilot';
import { Card, mount } from '@/pages/shell';
import { inviteCode, prettyCode } from '@/pages/invite';

/**
 * /join#CODE: where an invite link lands. It asks this computer to open the app at
 * sequence://join/CODE. If nothing opens within a moment the app is not installed, and the page says
 * what to do instead of leaving a dead end.
 */
const WAIT_MS = 2500;
type State = 'opening' | 'opened' | 'missing';

function Join() {
  const code = inviteCode(window.location.hash);
  const [state, setState] = useState<State>('opening');
  const [copied, setCopied] = useState(false);
  const left = useRef(false);
  const timer = useRef(0);

  const attempt = () => {
    if (!code) return;
    left.current = false;
    setState('opening');
    window.clearTimeout(timer.current);
    const a = document.createElement('a');
    a.href = `sequence://join/${code}`;
    document.body.appendChild(a);
    a.click();
    a.remove();
    timer.current = window.setTimeout(() => setState(left.current ? 'opened' : 'missing'), WAIT_MS);
  };

  useEffect(() => {
    if (!code) return;
    // The page losing focus is the only sign a browser gives that another app took the link.
    const mark = () => {
      left.current = true;
    };
    const seen = () => {
      if (document.hidden) mark();
    };
    window.addEventListener('blur', mark);
    window.addEventListener('pagehide', mark);
    document.addEventListener('visibilitychange', seen);
    attempt();
    return () => {
      window.removeEventListener('blur', mark);
      window.removeEventListener('pagehide', mark);
      document.removeEventListener('visibilitychange', seen);
      window.clearTimeout(timer.current);
    };
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [code]);

  if (!code) {
    return (
      <Card pilot={<Pilot who="messenger" live />}>
        <h1 id="bad">That is not a Nova invite.</h1>
        <p>The link is missing its code, or the code was cut short. Ask the person who sent it for a new link.</p>
        <a className="back" href="/">
          To the front page
        </a>
      </Card>
    );
  }

  const pretty = prettyCode(code);
  const copy = () => {
    navigator.clipboard?.writeText(pretty).then(() => {
      setCopied(true);
      window.setTimeout(() => setCopied(false), 1500);
    });
  };

  return (
    <Card pilot={<Pilot who="messenger" mood={state === 'opening' ? 'thinking' : state === 'opened' ? 'happy' : 'idle'} live />}>
      <h1>You are invited.</h1>
      <p id="state" className="working-line" data-state={state} data-done={state !== 'opening'} role="status">
        {state === 'opening' && (
          <>
            <Icon name="chevron-right" size={14} />
            <span className="shimmer">Opening Nova on this computer</span>
          </>
        )}
        {state === 'opened' && 'Nova opened. Finish joining in its window.'}
        {state === 'missing' && 'Nova did not open on this computer.'}
      </p>
      <div className="code-row">
        <code id="code">{pretty}</code>
        <button id="copy-code" type="button" className="btn btn-grey btn-sm" onClick={copy}>
          {copied ? 'Copied' : 'Copy code'}
        </button>
      </div>
      {state === 'missing' && (
        <div id="missing" style={{ display: 'grid', gap: 16 }}>
          <p>You need the app to join, and it is not ready to download yet. The install page says where each build stands.</p>
          <div className="card-acts">
            <button id="retry" type="button" className="btn btn-fill btn-decides" onClick={attempt}>
              Open again
            </button>
            <a className="btn btn-line" href="/install">
              See the install page
            </a>
          </div>
          <p className="fine">Already installed? In Nova, choose Join with a code in the workspace menu and paste the code above.</p>
        </div>
      )}
    </Card>
  );
}

mount(<Join />);
