# Other companies' logos (vendored)

The marks of the tools and services Nova works with, shown on the landing beside their names
(`src/landing/works-with.ts`, `src/landing/corpus.ts`). Each is one flat SVG, on a 24 grid unless its row says otherwise.

The page draws them the way it draws a Pilot: as one flat shape. `Brand` in `src/app/kit.tsx` uses the file
as a mask and the stylesheet fills it with the page's sky (`--logo-fill`: sky to deep sky by day, sky
to peach at night), so every mark is a crisp vector in one colour family and none is an `<img>` that a
filter has to recolour. The shapes themselves are never redrawn.

| File | Shown as | Source |
|------|----------|--------|
| claude-code.svg | Claude Code | simple-icons `claudecode` |
| openai.svg | Codex | simple-icons@11.6.0 `openai` (removed from later releases) |
| antigravity.svg | Antigravity | @lobehub/icons-static-svg@1.103.0 `antigravity` |
| grok.svg | Grok | @lobehub/icons-static-svg@1.103.0 `grok` |
| cursor.svg | Cursor | simple-icons `cursor` |
| opencode.svg | OpenCode | simple-icons `opencode` (black fill) |
| devin.svg | Devin | @lobehub/icons-static-svg@1.103.0 `devin` |
| gemini.svg | Gemini CLI | @lobehub/icons-static-svg@1.103.0 `gemini` |
| kiro.svg | Kiro | @lobehub/icons-static-svg@1.103.0 `kiro` |
| slack.svg | Slack | simple-icons `slack` (black fill) |
| google.svg | Google Workspace | Google's "G" (used as a shape, so its four colours do not show) |
| github.svg | GitHub | simple-icons@16.38.0 `github` |
| gmail.svg | Gmail | simple-icons@16.38.0 `gmail` |
| linear.svg | Linear | simple-icons@16.38.0 `linear` |
| notion.svg | Notion | simple-icons@16.38.0 `notion` |
| figma.svg | Figma | simple-icons@16.38.0 `figma` |
| jira.svg | Jira | simple-icons@16.38.0 `jira` |
| sentry.svg | Sentry | simple-icons@16.38.0 `sentry` |
| stripe.svg | Stripe | simple-icons@16.38.0 `stripe` |
| vercel.svg | Vercel | simple-icons@16.38.0 `vercel` |
| cloudflare.svg | Cloudflare | simple-icons@16.38.0 `cloudflare` |
| granola.svg | Granola | the spiral out of the wordmark on granola.ai's own home page, cut out by itself and not redrawn; its own 341 grid |
| postgresql.svg | Postgres | simple-icons@16.38.0 `postgresql` |

simple-icons is CC0-1.0; @lobehub/icons-static-svg is MIT. Granola's mark is in neither set, so it
comes from Granola's own site and is used only to name Granola. The marks remain trademarks of their
owners; the footer says so.

`sequence.svg` is not one of these: it is the earlier Sequence mark, pinned byte for byte by
`native/kit/tests/shared_mark.rs`, and no page shows it.

`tests/brand.test.mjs` fails when a page shows a logo that is not listed here, or when a file here is
no longer shown.
