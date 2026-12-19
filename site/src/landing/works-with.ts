/** The Pilot seats the homepage names. */
export type PilotKey = 'nova' | 'lead' | 'scout' | 'planner' | 'maker' | 'writer' | 'shipper' | 'reviewer' | 'guard' | 'auditor' | 'messenger' | 'night-shift';

/**
 * The coding tools a Pilot can run on, in the product's own order (`crates/core/src/providers.json`).
 * `pilot` is who stands on the tool while the row shows it: any Pilot can run on any of them.
 */
export const TOOLS = [
  { key: 'claude-code', name: 'Claude Code', logo: '/logos/claude-code.svg', pilot: 'lead' },
  { key: 'codex', name: 'Codex', logo: '/logos/openai.svg', pilot: 'shipper' },
  { key: 'antigravity', name: 'Antigravity', logo: '/logos/antigravity.svg', pilot: 'scout' },
  { key: 'grok', name: 'Grok', logo: '/logos/grok.svg', pilot: 'writer' },
  { key: 'cursor', name: 'Cursor', logo: '/logos/cursor.svg', pilot: 'maker' },
  { key: 'opencode', name: 'OpenCode', logo: '/logos/opencode.svg', pilot: 'planner' },
  { key: 'devin', name: 'Devin', logo: '/logos/devin.svg', pilot: 'messenger' },
] as const satisfies readonly { key: string; name: string; logo: string; pilot: PilotKey }[];
export type ToolKey = (typeof TOOLS)[number]['key'];
export const tool = (key: ToolKey) => TOOLS.find((t) => t.key === key)!;

/**
 * Everything else a team already has. Nova reaches each through a connector (an MCP server the person
 * adds, `crates/core/src/connectors.rs`). `scene` is one thing a Pilot does inside the tool, drawn the
 * way the tool shows it: a draft in the inbox, a message in a channel, a ticket moving, a deploy going
 * green, a file read into the brain and asked about. `did` is the line under it ('<Pilot> <did>').
 */
export type Scene =
  | { kind: 'mail'; to: string; subject: string; body: string[] }
  | { kind: 'message'; channel: string; text: string; reply: [who: string, text: string] }
  | { kind: 'ticket'; id: string; title: string; states: string[]; from: string }
  | { kind: 'deploy'; project: string; commit: string; url: string; steps: [what: string, note: string][] }
  | { kind: 'pull'; repo: string; number: string; title: string; checks: [what: string, note: string][] }
  | { kind: 'brain'; doc: string; where: string; ask: string; answer: string }
  | { kind: 'rows'; place: string; rows: [text: string, note: string][] };
export interface Plug {
  key: string;
  name: string;
  logo: string;
  pilot: PilotKey;
  did: string;
  scene: Scene;
}
export const PLUGS: readonly Plug[] = [
  { key: 'gmail', name: 'Gmail', logo: '/logos/gmail.svg', pilot: 'messenger', did: 'drafted it from the refund rule. You press send.', scene: { kind: 'mail', to: 'Maria at Acme', subject: 'Re: Refund on our annual plan', body: ['Hi Maria,', 'You are inside 30 days, so the full $190 goes back to your card today.', 'It shows on your statement in 3 to 5 days.'] } },
  { key: 'slack', name: 'Slack', logo: '/logos/slack.svg', pilot: 'shipper', did: 'posted it the moment the deploy went green', scene: { kind: 'message', channel: 'launch', text: 'The pricing page is live. What ran and who said OK is in the thread.', reply: ['Dana', 'Nice. Thank you, Shipper.'] } },
  { key: 'google', name: 'Google Workspace', logo: '/logos/google.svg', pilot: 'scout', did: 'reads your Drive into the brain, and answers from it', scene: { kind: 'brain', doc: 'Launch plan', where: 'Google Docs', ask: 'When do we go live?', answer: 'Thursday at ten. Dana wrote it in the launch plan.' } },
  { key: 'linear', name: 'Linear', logo: '/logos/linear.svg', pilot: 'planner', did: 'opened the ticket and handed it to Writer', scene: { kind: 'ticket', id: 'WEB-214', title: 'Invoice wording on annual plans', states: ['Todo', 'In progress', 'In review', 'Done'], from: 'From Sam’s message in #support' } },
  { key: 'vercel', name: 'Vercel', logo: '/logos/vercel.svg', pilot: 'shipper', did: 'deployed it after your OK', scene: { kind: 'deploy', project: 'acme-web', commit: 'Fix the refund form', url: 'acme.com/pricing', steps: [['Build', '41 s'], ['Checks', '14 passed'], ['Production', 'Ready']] } },
  { key: 'cloudflare', name: 'Cloudflare', logo: '/logos/cloudflare.svg', pilot: 'night-shift', did: 'shipped the site while you slept', scene: { kind: 'deploy', project: 'acme-site', commit: 'New pricing copy', url: 'acme.com', steps: [['Build', '18 s'], ['Preview', 'Ready'], ['Production', 'Live']] } },
  { key: 'github', name: 'GitHub', logo: '/logos/github.svg', pilot: 'shipper', did: 'opened the pull request and asked Reviewer', scene: { kind: 'pull', repo: 'acme/web', number: '483', title: 'Fix the refund form on annual plans', checks: [['Tests', '14 passed'], ['Review', 'Reviewer approved']] } },
  { key: 'notion', name: 'Notion', logo: '/logos/notion.svg', pilot: 'writer', did: 'keeps the handbook in the brain as it changes', scene: { kind: 'brain', doc: 'Handbook: Refunds', where: 'Notion', ask: 'Can people get their money back?', answer: 'Yes. A full refund inside 30 days, pro-rated after that.' } },
  { key: 'granola', name: 'Granola', logo: '/logos/granola.svg', pilot: 'scout', did: 'read the meeting into the brain', scene: { kind: 'brain', doc: 'Launch standup', where: 'Granola', ask: 'Who owns the checkout rollback?', answer: 'Sam. He took it at Monday’s standup.' } },
  { key: 'jira', name: 'Jira', logo: '/logos/jira.svg', pilot: 'reviewer', did: 'closed it when the fix shipped', scene: { kind: 'ticket', id: 'SUP-88', title: 'Customer cannot refund an annual plan', states: ['Open', 'In progress', 'Closed'], from: 'Linked to pull 483' } },
  { key: 'figma', name: 'Figma', logo: '/logos/figma.svg', pilot: 'maker', did: 'pulled the new frames from Figma', scene: { kind: 'rows', place: 'Checkout, v3', rows: [['Refund button, moved up', 'Frame 12'], ['Invoice screen', 'Frame 14']] } },
  { key: 'sentry', name: 'Sentry', logo: '/logos/sentry.svg', pilot: 'guard', did: 'read two new alerts in Sentry', scene: { kind: 'rows', place: 'web, production', rows: [['TypeError in RefundForm', 'Resolved'], ['Slow invoice PDF', 'New']] } },
  { key: 'stripe', name: 'Stripe', logo: '/logos/stripe.svg', pilot: 'lead', did: 'matched twelve payouts in Stripe', scene: { kind: 'rows', place: 'Payouts', rows: [['12 payouts, November', 'Matched'], ['1 refund, annual plan', '$190']] } },
  { key: 'postgres', name: 'Postgres', logo: '/logos/postgresql.svg', pilot: 'nova', did: 'ran a read-only query on Postgres', scene: { kind: 'rows', place: 'analytics', rows: [['Refunds by plan, last 30 days', '3 rows'], ['Annual: 31, monthly: 4', 'Read']] } },
];

/** Every line a scene shows once it has played out. */
export function sceneWords(s: Scene): string[] {
  switch (s.kind) {
    case 'mail':
      return [s.to, s.subject, ...s.body];
    case 'message':
      return [s.channel, s.text, s.reply[1]];
    case 'ticket':
      return [s.id, s.title, s.states[s.states.length - 1], s.from];
    case 'deploy':
      return [s.project, s.commit, s.url, ...s.steps.flat()];
    case 'pull':
      return [s.repo, s.number, s.title, ...s.checks.flat()];
    case 'brain':
      return [s.doc, s.where, s.ask, s.answer];
    case 'rows':
      return [s.place, ...s.rows.flat()];
  }
}
