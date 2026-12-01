import { useEffect, useMemo, useRef, useState } from 'react';
import { Icon } from '@/brand/Icon';
import { useInView, useReducedMotion } from '@/brand/motion';
import { Brand, Face } from '@/app/kit';
import { ASKS, BRAIN_SOURCES, DOCS, ask, metrics, words, type Hit, type Seat } from '@/landing/corpus';
import { Head } from './Meadow';

/**
 * The company brain as a search that works. A question can be typed or picked, the best passage comes
 * back as the answer with where it was read, and the same question can be asked from a friend's
 * Pilot's seat to see what it is not given. It reads as a thread: the question, then Nova's turn with
 * the search laid out in line (the sources it read, what the words found, what the meaning found),
 * then the answer and where it was read.
 */
const SEATS: { key: Seat; name: string }[] = [
  { key: 'you', name: 'You' },
  { key: 'scout', name: 'Dana’s Scout' },
];

function SourceMark({ source, size }: { source: Hit['doc']['source']; size: number }) {
  return <Brand src={source === 'meetings' ? '/logos/granola.svg' : BRAIN_SOURCES.find((s) => s.key === source)!.logo!} size={size} />;
}

function Passage({ hit }: { hit: Hit }) {
  const parts = hit.doc.text.split(/([A-Za-z0-9]+)/);
  return <p className="mw-hit-text">{parts.map((part, i) => (hit.matched.includes(words(part)[0] ?? '') ? <mark key={i}>{part}</mark> : part))}</p>;
}

function Cite({ hit }: { hit: Hit }) {
  return (
    <footer>
      <SourceMark source={hit.doc.source} size={16} />
      <span>
        {hit.doc.place}, {hit.doc.by}, {hit.doc.when}
      </span>
    </footer>
  );
}

export function Brain() {
  const reduced = useReducedMotion();
  const [ref, seen] = useInView<HTMLDivElement>({ threshold: 0.3 });
  const [query, setQuery] = useState<string>(ASKS[0]);
  const [seat, setSeat] = useState<Seat>('you');
  const [theirs, setTheirs] = useState(false);
  const [typing, setTyping] = useState(false);
  const round = useRef(0);

  // The page asks the questions in turn until the visitor asks one.
  useEffect(() => {
    if (!seen || theirs || reduced) return;
    let timer = 0;
    let n = 0;
    const type = () => {
      const text = ASKS[round.current % ASKS.length];
      n += 1;
      setQuery(text.slice(0, n));
      if (n < text.length) {
        setTyping(true);
        timer = window.setTimeout(type, 34);
      } else {
        setTyping(false);
        round.current += 1;
        n = 0;
        timer = window.setTimeout(type, 6000);
      }
    };
    round.current = Math.max(1, round.current);
    timer = window.setTimeout(type, 4000);
    return () => {
      clearTimeout(timer);
      setTyping(false);
    };
  }, [seen, theirs, reduced]);

  const settled = useRef<string>(ASKS[0]);
  if (!typing) settled.current = query;
  const asked = typing ? settled.current : query;
  const found = useMemo(() => ask(asked, seat), [asked, seat]);
  const t = found.trace;
  const m = useMemo(() => metrics(found, asked, seat), [found, asked, seat]);
  const lit = new Set(found.hits.map((h) => h.doc.source));
  const [top, ...rest] = found.hits;
  const pick = (q: string) => {
    setTheirs(true);
    setQuery(q);
  };
  const scout = seat === 'scout';

  return (
    <section id="brain" className="mw-section" aria-labelledby="brain-h">
      <Head id="brain-h" title="Ask the whole company">
        One search across everything your team knows. Every answer shows its source.
      </Head>
      <div className="mw-brain" ref={ref}>
        <div className="mw-chat">
          <div className="mw-thread" role="region" aria-live="polite" aria-label="What the brain found">
            {asked.trim() && (
              <div className="nv-turn" data-from="you" key={`q-${asked}`}>
                <p className="nv-bub">
                  {scout && (
                    <span className="mw-asker">
                      <Face who="scout" size={16} /> Dana’s Scout asks
                    </span>
                  )}
                  {asked}
                </p>
              </div>
            )}
            <div className="nv-turn mw-turn" data-from="pilot" key={`a-${asked}-${seat}`}>
              <p className="mw-turn-who">
                <Face who="nova" size={20} live mood={typing ? 'thinking' : 'happy'} />
                <b>Nova</b>
                <span>
                  read {t.read} documents in {m.total} ms{m.sources ? `, ${m.sources} ${m.sources === 1 ? 'source' : 'sources'} cited` : ''}
                </span>
              </p>
              <div className="mw-hits">
                {top && (
                  <article className="nv-bub mw-hit mw-hit-top" key={top.doc.id}>
                    <Passage hit={top} />
                    <Cite hit={top} />
                  </article>
                )}
                {found.walled && (
                  <p className="mw-wall">
                    <Icon name="lock" size={16} />
                    {top ? 'One more is marked finance. Dana’s Scout is not given it.' : 'The answer is marked finance. Dana’s Scout is not given it, and is told so.'}
                  </p>
                )}
                {!top && !found.walled && <p className="nv-bub mw-none">{asked.trim() ? 'Nothing in the brain about that. I won’t guess.' : `${DOCS.length} documents from ${BRAIN_SOURCES.length} sources. Ask me anything.`}</p>}
                {rest.slice(0, 2).map((h) => (
                  <article className="mw-hit mw-hit-also" key={h.doc.id}>
                    <Passage hit={h} />
                    <Cite hit={h} />
                  </article>
                ))}
              </div>
            </div>
          </div>

          <div className="mw-ask">
            <form className="mw-ask-box" role="search" onSubmit={(e) => (e.preventDefault(), setTheirs(true))}>
              <input
                value={query}
                onChange={(e) => pick(e.target.value)}
                onFocus={() => setTheirs(true)}
                placeholder="Ask the company anything"
                aria-label="Ask the company brain"
                maxLength={120}
                spellCheck={false}
                autoComplete="off"
                enterKeyHint="send"
              />
              <button type="submit" className="nv-round nv-send" aria-label="Ask" disabled={!query.trim()}>
                <Icon name="arrow-up" size={18} />
              </button>
            </form>
            <ul className="mw-asks" aria-label="Questions to try">
              {ASKS.map((q, i) => (
                <li key={q} style={{ '--i': i } as React.CSSProperties}>
                  <button type="button" aria-pressed={asked === q} onClick={() => pick(q)}>
                    {q}
                  </button>
                </li>
              ))}
            </ul>
          </div>
        </div>

        <aside className="mw-why" aria-label="How Nova found it">
          <div className="mw-seat" role="group" aria-label="Ask as">
            {SEATS.map((s) => (
              <button type="button" key={s.key} aria-pressed={seat === s.key} onClick={() => (setTheirs(true), setSeat(s.key))}>
                {s.key === 'scout' ? <Face who="scout" size={16} /> : <Icon name="user-check" size={16} />}
                {s.name}
              </button>
            ))}
          </div>
          <dl className="mw-stats" key={`m-${asked}-${seat}`}>
            <div>
              <dt>Searched</dt>
              <dd>{t.read}</dd>
            </div>
            <div>
              <dt>Time</dt>
              <dd>
                {m.total}
                <small>ms</small>
              </dd>
            </div>
            <div>
              <dt>Match</dt>
              <dd>
                {m.match ?? '–'}
                {m.match !== null && <small>%</small>}
              </dd>
            </div>
          </dl>
          <ol className="mw-trace" key={`t-${asked}-${seat}`}>
            <li>
              <b>Read {t.read} documents<em>{m.ms[0]} ms</em></b>
              <span>{t.held ? `${t.held} marked finance is held back from Dana’s Scout.` : 'Everything you can see.'}</span>
              <ul className="mw-sources" aria-label="Where it read">
                {BRAIN_SOURCES.map((s) => (
                  <li key={s.key} data-lit={lit.has(s.key)} title={s.key === 'meetings' ? 'Granola' : s.name}>
                    <SourceMark source={s.key} size={16} />
                  </li>
                ))}
              </ul>
            </li>
            <li data-on={t.byWords > 0}>
              <b>{t.byWords ? `${t.byWords} by words` : 'No word matches'}<em>{m.ms[1]} ms</em></b>
              {t.byWords > 0 && <span className="mw-chips">{t.terms.map((w) => <i key={w}>{w}</i>)}</span>}
            </li>
            <li data-on={t.byMeaning > 0}>
              <b>{t.byMeaning ? `${t.byMeaning} by meaning` : 'Nothing close in meaning'}<em>{m.ms[2]} ms</em></b>
              {t.byMeaning > 0 && <span className="mw-chips">{t.ideas.map((w) => <i key={w}>{w}</i>)}</span>}
            </li>
            <li data-on={Boolean(top)}>
              <b>{top ? 'Answered' : 'No answer'}<em>{m.ms[3]} ms</em></b>
              <span>{top ? `From ${top.doc.place}, cited.` : 'It says so, and does not guess.'}</span>
            </li>
          </ol>
        </aside>
      </div>
    </section>
  );
}
