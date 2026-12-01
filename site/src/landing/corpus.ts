/**
 * The company brain, small enough to run in a page. It searches the way Nova's corpus does
 * (`crates/core/src/corpus/query.rs`): one ranking by words, one by meaning, the two fused by
 * reciprocal rank, filtered by what the asking seat may read, each hit saying which ranking found it.
 * When neither ranking finds anything it says so: a Pilot that has no source does not guess.
 *
 * The documents are made up. The "meaning" ranking here is a hand-made table of ideas, standing in
 * for the embedding model Nova runs on the person's own computer.
 */
export type SourceKey = 'slack' | 'mail' | 'drive' | 'github' | 'linear' | 'notion' | 'meetings';

/** A source is drawn with its company's mark, or with an icon when it is not one company's (meetings). */
export const BRAIN_SOURCES: { key: SourceKey; name: string; logo?: string; icon?: 'mic' }[] = [
  { key: 'slack', name: 'Slack', logo: '/logos/slack.svg' },
  { key: 'mail', name: 'Gmail', logo: '/logos/gmail.svg' },
  { key: 'drive', name: 'Google Drive', logo: '/logos/google.svg' },
  { key: 'github', name: 'GitHub', logo: '/logos/github.svg' },
  { key: 'linear', name: 'Linear', logo: '/logos/linear.svg' },
  { key: 'notion', name: 'Notion', logo: '/logos/notion.svg' },
  { key: 'meetings', name: 'Meetings', icon: 'mic' },
];

export interface Doc {
  id: string;
  source: SourceKey;
  /** Where in the source: a channel, a file, an issue. */
  place: string;
  title: string;
  by: string;
  when: string;
  text: string;
  /** Who may read it: '' is everyone in the workspace, else a grant the seat must hold. */
  acl: '' | 'finance';
  /** The ideas it is about, for the ranking by meaning. */
  about: Partial<Record<Idea, number>>;
}

type Idea = 'design' | 'refund' | 'pricing' | 'breakage' | 'checkout' | 'launch' | 'onboarding' | 'runway' | 'funnel' | 'owner' | 'deploy' | 'complaints';

export const DOCS: readonly Doc[] = [
  {
    id: 'refund-rule',
    source: 'slack',
    place: '#support',
    title: 'Refunds on annual plans',
    by: 'Priya',
    when: '14 Oct',
    text: 'Decided: annual plans get a full refund inside 30 days, pro-rated after that. Dana signed it off.',
    acl: '',
    about: { refund: 1, pricing: 0.3 },
  },
  {
    id: 'pricing-q4',
    source: 'drive',
    place: 'Pricing, Q4',
    title: 'Pricing, Q4',
    by: 'Dana',
    when: '2 Oct',
    text: 'The Team plan moves to 12 dollars a seat in January. Annual billing keeps two months free.',
    acl: '',
    about: { pricing: 1 },
  },
  {
    id: 'safari-checkout',
    source: 'github',
    place: 'acme/web, issue 482',
    title: 'Checkout fails on Safari 17',
    by: 'Sam',
    when: '21 Oct',
    text: 'The Apple Pay sheet closed before the payment was confirmed. Fixed by waiting for the confirm event.',
    acl: '',
    about: { breakage: 1, checkout: 1 },
  },
  {
    id: 'refund-form',
    source: 'linear',
    place: 'WEB-212',
    title: 'Refund form rejects annual plans',
    by: 'Shipper',
    when: '9 Nov',
    text: 'The form assumed monthly invoices. In progress, owned by Shipper, due before launch.',
    acl: '',
    about: { refund: 0.8, breakage: 0.7, owner: 0.4 },
  },
  {
    id: 'standup',
    source: 'meetings',
    place: 'Launch standup',
    title: 'Launch standup, 3 Nov',
    by: 'Dana, Sam',
    when: '3 Nov',
    text: 'Dana: the pricing page ships Thursday. Sam owns the checkout rollback plan.',
    acl: '',
    about: { launch: 0.8, owner: 1, deploy: 0.4, checkout: 0.3 },
  },
  {
    id: 'onboarding',
    source: 'notion',
    place: 'Handbook',
    title: 'Your first week',
    by: 'Priya',
    when: '1 Sep',
    text: 'Day one: laptop, sign-ins, meet your Pilots. By Friday: ship one small fix with Reviewer reading it.',
    acl: '',
    about: { onboarding: 1 },
  },
  {
    id: 'funnel',
    source: 'drive',
    place: 'Signup funnel notes',
    title: 'Signup funnel notes',
    by: 'Scout',
    when: '28 Oct',
    text: '42 percent leave at the email step. Magic links cut that to 31 percent in the test.',
    acl: '',
    about: { funnel: 1 },
  },
  {
    id: 'launch-date',
    source: 'slack',
    place: '#launch-notes',
    title: 'Launch date',
    by: 'Dana',
    when: '5 Nov',
    text: 'We go live Thursday 12 November at 10:00. Messenger posts the note to customers.',
    acl: '',
    about: { launch: 1 },
  },
  {
    id: 'runway',
    source: 'drive',
    place: 'Finance',
    title: 'Runway, November',
    by: 'Dana',
    when: '1 Nov',
    text: 'Fourteen months of runway at the current burn. The hiring freeze lifts in February.',
    acl: 'finance',
    about: { runway: 1 },
  },
  {
    id: 'deploys',
    source: 'github',
    place: 'acme/web',
    title: 'How we deploy',
    by: 'Sam',
    when: '12 Sep',
    text: 'Main deploys to production once the checks pass. A rollback is one command and takes a minute.',
    acl: '',
    about: { deploy: 1 },
  },
  {
    id: 'complaints',
    source: 'slack',
    place: '#support',
    title: 'This week in support',
    by: 'Messenger',
    when: '16 Nov',
    text: '31 reports about the refund form, 9 about slow invoices, 4 about late login emails.',
    acl: '',
    about: { complaints: 1, refund: 0.5 },
  },
  {
    id: 'invoice-speed',
    source: 'linear',
    place: 'WEB-198',
    title: 'Invoices take 20 seconds to open',
    by: 'Reviewer',
    when: '11 Nov',
    text: 'The PDF is rebuilt on every view. Cache it after the first one. Not started.',
    acl: '',
    about: { breakage: 0.6, complaints: 0.3 },
  },
  {
    id: 'po-number',
    source: 'mail',
    place: 'Inbox',
    title: 'Invoice question from Acme',
    by: 'Messenger',
    when: '13 Nov',
    text: 'Acme asked whether an invoice can carry a purchase order number. It can. Messenger drafted the reply.',
    acl: '',
    about: { complaints: 0.3, pricing: 0.3 },
  },
];

/**
 * What comes in while the visitor watches: a meeting that just ended, a mail, a decision, a merge. Each
 * becomes searchable the moment it lands, the way a sync adds to the corpus.
 */
export const ARRIVALS: readonly Doc[] = [
  {
    id: 'design-review',
    source: 'meetings',
    place: 'Design review',
    title: 'Design review, 18 Nov',
    by: 'Maker, Dana',
    when: 'just now',
    text: 'Maker showed the new invoice screen. Dana asked for the refund button to move up. Agreed for Thursday.',
    acl: '',
    about: { design: 1, refund: 0.3 },
  },
  {
    id: 'customer-mail',
    source: 'mail',
    place: 'Inbox',
    title: 'Re: refund on our annual plan',
    by: 'A customer',
    when: 'just now',
    text: 'We paid for a year in March and want to cancel. Can we get part of it back?',
    acl: '',
    about: { refund: 0.9, complaints: 0.4 },
  },
  {
    id: 'go-no-go',
    source: 'slack',
    place: '#launch-notes',
    title: 'Go or no go',
    by: 'Dana',
    when: 'just now',
    text: 'Go. Checkout is stable and the rollback was rehearsed twice.',
    acl: '',
    about: { launch: 0.8, deploy: 0.5 },
  },
  {
    id: 'merge-483',
    source: 'github',
    place: 'acme/web, pull 483',
    title: 'Refund form accepts annual plans',
    by: 'Shipper',
    when: 'just now',
    text: 'Merged. Reviewer approved it and 14 checks passed.',
    acl: '',
    about: { refund: 0.7, breakage: 0.4, deploy: 0.3 },
  },
];
/** The question the page offers once the design review has come in: nothing answered it before. */
export const LATE_ASK = 'What came out of the design review?';

/** Words that carry an idea without being in any document: how "money back" finds the refund rule. */
const MEANS: Record<string, Idea[]> = {
  design: ['design'], mockup: ['design'], screen: ['design'], layout: ['design'],
  refund: ['refund'], reimburse: ['refund'], 'money back': ['refund'], cancel: ['refund'], return: ['refund'],
  price: ['pricing'], pricing: ['pricing'], cost: ['pricing'], charge: ['pricing'], expensive: ['pricing'], fee: ['pricing'], 'how much': ['pricing'],
  broken: ['breakage'], broke: ['breakage'], break: ['breakage'], bug: ['breakage'], crash: ['breakage'], error: ['breakage'], outage: ['breakage'], wrong: ['breakage'], slow: ['breakage'],
  checkout: ['checkout'], payment: ['checkout'], pay: ['checkout'], card: ['checkout'], buy: ['checkout'], purchase: ['checkout'],
  launch: ['launch'], release: ['launch'], 'go live': ['launch'], deadline: ['launch'], when: ['launch'], date: ['launch'],
  onboarding: ['onboarding'], 'new hire': ['onboarding'], joiner: ['onboarding'], 'first day': ['onboarding'], starting: ['onboarding'], newcomer: ['onboarding'],
  runway: ['runway'], cash: ['runway'], burn: ['runway'], 'money left': ['runway'], budget: ['runway'], hiring: ['runway'],
  funnel: ['funnel'], conversion: ['funnel'], 'drop off': ['funnel'], 'sign up': ['funnel'], signup: ['funnel'], register: ['funnel'],
  who: ['owner'], owner: ['owner'], owns: ['owner'], responsible: ['owner'],
  deploy: ['deploy'], rollback: ['deploy'], revert: ['deploy'], undo: ['deploy'], production: ['deploy'], ship: ['deploy', 'launch'],
  complain: ['complaints'], complaint: ['complaints'], unhappy: ['complaints'], angry: ['complaints'], customers: ['complaints'], feedback: ['complaints'],
};

const STOP = new Set(
  'a an and are as at be but by can did do does for from had has have how i in is it its me my of on or our so than that the their them then there these they this to us was we were what when where which who why will with you your about into over after before not no yes any all get got'.split(' '),
);

/** Lower-case words with the commonest endings taken off, so "refunds" meets "refund". */
export function words(text: string): string[] {
  return (text.toLowerCase().match(/[a-z0-9]+/g) ?? []).map(stem);
}
function stem(w: string): string {
  if (w.length > 5 && w.endsWith('ing')) return w.slice(0, -3);
  if (w.length > 4 && w.endsWith('ed')) return w.slice(0, -2);
  if (w.length > 4 && w.endsWith('es') && !w.endsWith('ses')) return w.slice(0, -1);
  if (w.length > 3 && w.endsWith('s') && !w.endsWith('ss')) return w.slice(0, -1);
  return w;
}

export type Why = 'words' | 'meaning' | 'words + meaning';
export interface Hit {
  doc: Doc;
  why: Why;
  /** The query's words found in the document, for the page to underline. */
  matched: string[];
}
export interface Found {
  hits: Hit[];
  /** Ranked documents that did not fit the answer. */
  leftOut: number;
  /** True when a document the owner could read would have ranked, and this seat may not read it. */
  walled: boolean;
  /** How the answer was reached, step by step, for the page to show. */
  trace: Trace;
}
export interface Trace {
  /** Documents this seat may read, and the ones held back from it before the search. */
  read: number;
  held: number;
  /** The question's words that some document contains, and how many documents the words found. */
  terms: string[];
  byWords: number;
  /** The ideas the question carries, and how many documents are close to them. */
  ideas: string[];
  byMeaning: number;
}

export type Seat = 'you' | 'scout';
/** What each seat may read besides the documents open to everyone. */
export const GRANTS: Record<Seat, readonly string[]> = { you: ['finance'], scout: [] };

const RRF_K = 60;
/** A match by meaning has to be at least this close. Below it the search abstains. */
const COSINE_FLOOR = 0.3;
const SHOWN = 3;

function ideasOf(query: string): Map<Idea, number> {
  const q = ` ${query.toLowerCase().replace(/[^a-z0-9]+/g, ' ')} `;
  const stems = new Set(words(query));
  const out = new Map<Idea, number>();
  for (const [phrase, ideas] of Object.entries(MEANS)) {
    const found = phrase.includes(' ') ? q.includes(` ${phrase} `) : stems.has(stem(phrase));
    if (found) for (const idea of ideas) out.set(idea, (out.get(idea) ?? 0) + 1);
  }
  return out;
}

function cosine(a: Map<Idea, number>, b: Partial<Record<Idea, number>>): number {
  let dot = 0;
  let na = 0;
  let nb = 0;
  for (const v of a.values()) na += v * v;
  for (const [k, v] of Object.entries(b)) {
    nb += v * v;
    dot += v * (a.get(k as Idea) ?? 0);
  }
  return na && nb ? dot / Math.sqrt(na * nb) : 0;
}

function rank(query: string, docs: readonly Doc[]): { hits: Hit[]; ranked: number; terms: string[]; byWords: number; ideas: string[]; byMeaning: number } {
  const terms = [...new Set(words(query).filter((w) => !STOP.has(w) && w.length > 1))];
  const bags = docs.map((d) => words(`${d.title} ${d.title} ${d.place} ${d.text}`));
  const avg = bags.reduce((n, b) => n + b.length, 0) / (bags.length || 1);

  // By words: BM25 over the title (counted twice), the place and the text.
  const byWords = docs
    .map((doc, i) => {
      const matched: string[] = [];
      let score = 0;
      for (const t of terms) {
        const tf = bags[i].filter((w) => w === t).length;
        if (!tf) continue;
        matched.push(t);
        const df = bags.filter((b) => b.includes(t)).length;
        const idf = Math.log(1 + (docs.length - df + 0.5) / (df + 0.5));
        score += (idf * tf * 2.2) / (tf + 1.2 * (0.25 + (0.75 * bags[i].length) / avg));
      }
      return { doc, score, matched };
    })
    .filter((r) => r.score > 0)
    .sort((a, b) => b.score - a.score);

  // By meaning: the ideas the question carries against the ideas each document is about.
  const ideas = ideasOf(query);
  const byMeaning = docs
    .map((doc) => ({ doc, score: cosine(ideas, doc.about) }))
    .filter((r) => r.score >= COSINE_FLOOR)
    .sort((a, b) => b.score - a.score);

  const fused = new Map<string, { doc: Doc; score: number; words: boolean; meaning: boolean; matched: string[] }>();
  byWords.forEach((r, i) => fused.set(r.doc.id, { doc: r.doc, score: 1 / (RRF_K + i + 1), words: true, meaning: false, matched: r.matched }));
  byMeaning.forEach((r, i) => {
    const had = fused.get(r.doc.id);
    if (had) {
      had.score += 1 / (RRF_K + i + 1);
      had.meaning = true;
    } else fused.set(r.doc.id, { doc: r.doc, score: 1 / (RRF_K + i + 1), words: false, meaning: true, matched: [] });
  });
  const all = [...fused.values()].sort((a, b) => b.score - a.score);
  return {
    terms: terms.filter((t) => byWords.some((r) => r.matched.includes(t))),
    byWords: byWords.length,
    ideas: [...ideas.keys()],
    byMeaning: byMeaning.length,
    ranked: all.length,
    hits: all.slice(0, SHOWN).map((r) => ({ doc: r.doc, why: r.words && r.meaning ? 'words + meaning' : r.words ? 'words' : 'meaning', matched: r.matched })),
  };
}

/**
 * The best passages `seat` may read for `query`. A document the seat may not read is never ranked:
 * it is filtered out before the search, as the corpus filters in SQL.
 */
export function ask(query: string, seat: Seat = 'you', docs: readonly Doc[] = DOCS): Found {
  const may = (s: Seat) => docs.filter((d) => d.acl === '' || GRANTS[s].includes(d.acl));
  const readable = may(seat);
  const { hits, ranked, terms, byWords, ideas, byMeaning } = rank(query, readable);
  const owner = seat === 'you' ? null : rank(query, may('you'));
  const walled = Boolean(owner && owner.hits.some((h) => h.doc.acl !== '' && !GRANTS[seat].includes(h.doc.acl)));
  const trace = { read: readable.length, held: docs.length - readable.length, terms, byWords, ideas, byMeaning };
  return { hits, leftOut: Math.max(0, ranked - hits.length), walled, trace };
}

/**
 * What the search cost, for the page to show as numbers. The page runs no model, so the times are
 * stand-ins shaped like Nova's own (a few ms to read the index, more for the ranking by meaning),
 * steady for a given question so they do not jitter as the visitor looks.
 */
export interface Metrics {
  /** Milliseconds per step: read, by words, by meaning, answer. */
  ms: [number, number, number, number];
  total: number;
  /** How sure the answer is, 0 to 100, or null when there is none. */
  match: number | null;
  /** Sources that gave a passage. */
  sources: number;
}
export function metrics(found: Found, query: string, seat: Seat): Metrics {
  let h = 2166136261;
  for (const c of `${seat}:${query.trim().toLowerCase()}`) h = Math.imul(h ^ c.charCodeAt(0), 16777619) >>> 0;
  const r = (n: number) => {
    h = Math.imul(h ^ (h >>> 15), 2246822507) >>> 0;
    return h % n;
  };
  const t = found.trace;
  const ms: Metrics['ms'] = [2 + r(3), t.terms.length ? 3 + t.byWords + r(4) : 1, t.ideas.length ? 9 + 2 * t.byMeaning + r(8) : 2, found.hits.length ? 4 + r(5) : 1];
  const top = found.hits[0];
  const match = !top ? null : top.why === 'words + meaning' ? 90 + r(8) : top.why === 'words' ? 76 + r(9) : 64 + r(12);
  return { ms, total: ms.reduce((a, b) => a + b, 0), match, sources: new Set(found.hits.map((x) => x.doc.source)).size };
}

/** Questions the page offers. Each one shows a different way of finding. */
export const ASKS = ['What did we decide about refunds?', 'Can people get their money back?', 'Who owns the checkout rollback?', 'How long is our runway?'] as const;
