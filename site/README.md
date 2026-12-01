# trysequence.app

<img src="public/brand/nova-icon-180.png" alt="Nova" width="72" height="72" />

The Sequence Nova site: one landing and two small pages. **Vite, React and TypeScript, hand-written CSS.**
No utility framework and no motion library.

The n is the icon: the tab, the home screen (`public/brand/nova-icon-*`) and the landing's top bar,
where it stands by itself, in ink by day and in paper by night. The word `nova` is said once on the
first screen, in the greeting, where Nova's name is the logo itself set on the headline's line, and
signed once in the footer. The close does not say it again.

**A phone is shown the talk first.** The page starts in its own mode before any stylesheet arrives, so
a dark phone never flashes blue. One sky picture is fetched, the night's in dark and the half-size one
at 760 px and under. Everything under the talk (`src/landing/Rest.tsx`) is fetched after the first
screen is drawn. On a slow phone (1.6 Mbit, a processor four times slower) the first screen went from
2.9 s and 480 KB to 1.7 s and 297 KB.

## The idea

The landing is **a talk with Nova that builds your company while you watch.** It opens on the sky with
Nova's first question already asked, a big box ready to type in, and the choices under it. Nothing on
the page explains itself in small print: no hints under a box, no key named in it.

| part | what it is | what the visitor can do |
| --- | --- | --- |
| the talk (`#top`) | Nova asks five things: the plans you pay for, how many people, the work, where the knowledge lives, how much to ask. The first answer opens the app in a window that floats over the page. Each answer adds a row to its sidebar and opens what it made in the pane beside the chat, which cannot be shut. One approval is asked, then a receipt lists it all | tap a choice or type anything; go back one step; start over from the mark in the top bar |
| after the setup | the first hire's room opens and answers one job. Every row in the sidebar opens: Pilots, channels, people, Mission Control, and the coding thread, which is a room of its own: the run on record, then the next one live, with its steps, the change, one approval and a receipt | message a Pilot; run the thread and approve or decline it; watch a friend's Pilot ask yours; add a friend when it is just you |
| a company you can talk to (`#company`) | four cards on the page's hills, day in light and night in dark (`src/meadow/Cards.tsx`): any subscription on a dial; Pilots talk to Pilots, three exchanges where yours shares all, part or none; plug in the rest, each tool shown from inside (a draft in Gmail, a post in Slack, a ticket moving in Linear, a deploy going green on Vercel and Cloudflare, a file read into the brain and asked about); every device in step | press a tool; pick what the friend's Pilot asks; press a plug, send the draft; approve on the laptop or the phone |
| the company brain (`#brain`) | a thread with Nova over a search that works (`src/meadow/Brain.tsx`): the question, then Nova's turn with the search in line (the sources it read, what the words found, what the meaning found), then the answer and where it was read | type a question or pick one; ask it from a friend's Pilot's seat and see what it is not given |
| what is yours stays yours | four facts, the same for one person and for a whole company. It never says there is no account: joining is one click | |
| side by side (`#compare`) | a chart of marks against four kinds of tool (chat apps, team workspaces, AI chatbots, coding agents), each with the products it means. No legend: the marks and the column names say it | open the sentence behind a line |
| the close and the footer | one line and one way in, on the same hills, with the twelve Pilots standing on them in grey; then the name and three links | press a Pilot to hire it: it takes its colour and says what it does |

**Nothing in the talk reaches a model or leaves the page.** `src/hello/script.ts` reads each answer for
the words it knows and asks again when it finds none, so anything can be typed. `src/hello/Rooms.tsx`
holds what each room says after the setup. Left alone, Nova types the offered answer itself and moves
on; a key or a tap hands the talk to the visitor. Typing with nothing clicked goes into Nova's box while
the top of the page is in sight; further down, the keys belong to the page. All of it rests when the
system asks for less motion. The window never takes the whole screen, and the wheel over the talk goes
on to the page once the talk has no more to scroll. Once the page moves, the top bar blurs what passes
under it: no band of colour and no shadow. On a phone the sidebar is hidden: the talk, the first hire's
room and the way back to Nova remain.

`src/landing/works-with.ts` lists the coding tools in the product's own order
(`crates/core/src/providers.json`) and the other tools a connector reaches. Other companies' marks are
drawn like Pilots: one flat shape filled with the page's sky (`Brand` in `src/app/kit.tsx`,
`public/logos/README.md`).

**The brain on the page is a real search** (`src/landing/corpus.ts`), a small copy of
`crates/core/src/corpus/query.rs`: a ranking by words and a ranking by meaning, fused by reciprocal
rank, filtered by what the asking seat may read, silent when nothing is close enough. Its dozen
documents are made up, and its "meaning" is a hand-made table of ideas standing in for the embedding
model Nova runs locally.

**The link preview** is `public/brand/og-nova.png` (1200 by 630): the sky, the name, "A company you
can talk to." and the twelve Pilots, set in the landing's own type by
`scripts/make-raster.mjs --og <a running site>`. Every page names it on the `www` address, because
the bare domain answers with a redirect. When the picture changes, change its file name too: sites
that show previews keep the old one by its address.

## The brand

**Good Company** (`docs/brand/concepts/good-company/`) is the source for every value, and the site reads
it instead of copying it:

| what | where it comes from |
| --- | --- |
| Logo files in `public/brand/*.svg` | copied byte for byte by `scripts/make-brand.mjs` |
| The live wordmark (`src/brand/logo.gen.ts`) | geometry read out of the logo files by the same script |
| The twelve Pilots and the colours they wear | `pilots.json` and `tokens.json`, imported by `src/brand/pilots.ts` |
| How a Pilot is drawn | the `open-bot-avatar` engine, never a traced file (`src/brand/Pilot.tsx`) |
| Icons (`src/brand/icons.gen.ts`) | Hugeicons paths under the names `icons.json` allows |
| Sky plates (`public/brand/sky-*.jpg`) | the book's own generator, `backgrounds/blend.js`, at 2400 wide |
| Colours, corners, type (`src/brand/brand.css`) | `tokens.json`; `tests/brand.test.mjs` fails on a colour the book does not name |
| Type | Funnel Display, Inter Tight, Geist Mono, served from `public/fonts` (OFL, licence beside them) |

The book marks Good Company as a concept that the app is still adopting. Until the app has it, the older
mark files in `public/` (`sequence-mark*.svg`, `nova-mark*.svg`, `favicon.*`, `icon-*.png`,
`apple-touch-icon.png`, `logos/sequence.svg`) and `src/nova/bots.ts` stay exactly as they are: native
guards pin them (`native/kit/tests/shared_mark.rs`, `scripts/brand-pilot.test.mjs`). No page links to them.

## Layout

| path | role |
| --- | --- |
| `index.html`, `install.html`, `join.html` | the three Vite entries, served at `/`, `/install`, `/join` |
| `src/landing/` | the page itself (`Landing.tsx`), the sections fetched after the first screen (`Rest.tsx`), the comparison chart, the brain's search and the tool lists |
| `src/hello/` | the talk with Nova: what it asks and how it reads an answer, the window, the rooms after the setup |
| `src/meadow/` | the top bar (`Nav.tsx`), the four cards (`Cards.tsx`), the brain (`Brain.tsx`), what stays yours, the close and the footer |
| `src/app/` | the app's own parts as the page draws them: sidebar, rows, bubbles, composer, light and dark |
| `src/sky/` | the sky and the hills, drawn live |
| `src/brand/` | tokens, type, buttons, marks, the Pilot, the wordmark, icons |
| `src/pages/` | the card the two small pages share, and the invite code rules |
| `src/nova/bots.ts` | the web mirror of the native bot motion, pinned sample for sample by `tests/bot-pose.test.mjs` |
| `scripts/make-brand.mjs` | installs the brand files from the book |
| `scripts/make-raster.mjs` | renders the PNG icons, the half-size skies and the link-preview picture in Chrome |
| `scripts/merge-nova.mjs`, `scripts/stamp-build.mjs` | the two build steps after Vite: merge `../site-nova/public`, write `dist/build.txt` |
| `public/_headers`, `public/_redirects`, `vercel.json`, `wrangler.toml` | hosting |

## The two small pages

- `/install` says where each computer's build stands. Nothing has shipped, so it offers no download and no
  command. Nothing here may promise one until a build exists.
- `/join#CODE` is where an invite link lands. It asks the computer to open `sequence://join/CODE`; when
  nothing opens it says so, keeps the code on screen to copy, and points at `/install`.

Every page follows the system's light or dark setting. On the landing the moon in the footer changes it.

## Old addresses

`/factory`, `/threads`, `/pointcast`, `/benchmarks` and `/app/*` no longer have pages. Each goes to the
front page with a 302 (`public/_redirects` for Cloudflare, `vercel.json` for Vercel, the same list in both).

## Local

```bash
cd site
npm ci
npm run dev        # http://127.0.0.1:5173
npm run build      # tsc, vite, merge-nova, build stamp
npm run preview    # the built site on http://127.0.0.1:4173
npm test           # needs the build; the browser tests need Chrome (SEQ_CHROME, or the usual install)
```

To refresh brand files after the book changes:

```bash
node scripts/make-brand.mjs                              # logo files and logo.gen.ts
node scripts/make-brand.mjs --icons <dir>                # also icons.gen.ts, from a checkout of @hugeicons/core-free-icons 4.4.0
node scripts/make-raster.mjs --og http://127.0.0.1:4173/ # PNG icons and public/brand/og.png
```

## Tests

| file | what it proves | what it reads |
| --- | --- | --- |
| `tests/brand.test.mjs` | the site follows the book: logo bytes, generated geometry, icon names, colours, three typefaces, no other origin; every other company's logo is a vendored file with its source; every page's link preview draws | source and `public/` against the book |
| `tests/invite.test.mjs` | invite codes | the pure functions |
| `tests/hello.test.mjs` | how Nova reads an answer: plans, a tool not on the list, one person or a team, work, places, rules; every tile and every offered answer is one its reader takes | the pure functions |
| `tests/cloudflare.test.mjs` | the hosting contract: headers, routes, redirects on both hosts, no Functions, 25 MiB | config, and `dist/` |
| `tests/brain.test.mjs` | the company brain's search: words, meaning, both, silence with no source, a seat never given what its grants do not cover | the pure functions |
| `tests/browser.test.mjs` | the built pages work when driven: the talk from the first question to the receipt, typed answers, back and start over, typing with nothing clicked, the window floating over a page that still scrolls (the wheel over the talk too), the pane that cannot be shut, every room after the setup, the thread run and approved, Nova answering by itself when left alone, the four cards (the dial and its spoke, three exchanges, every tool's scene, both devices), the brain asked from two seats, what stays yours, the blurred top bar, the footer, day in light and night in dark, the chart, every link, `/install`, `/join`, old addresses, reduced motion, nothing cut off or scrolling sideways on a phone | `dist/` in headless Chrome |
| `tests/bot-pose.test.mjs`, `tests/build-stamp.test.mjs` | the native motion mirror; the build stamp | fixtures |

The repository gate runs the build and then these (`node scripts/verify.mjs touched`).

## Deploy

Cloudflare Pages, root directory `site`, install `npm ci`, build `npm run pages:build`, output `dist`.
Static only: no Functions, Workers, R2, KV or Durable Objects. The Vercel project builds the same way
(`vercel.json`). A merge to `main` deploys.
