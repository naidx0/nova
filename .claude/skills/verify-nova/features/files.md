# Files and pages beside a chat

An answer that links a file in the chat's folder shows it as a chip under the words (Doc for Markdown, Page for
HTML). Clicking a chip opens it inside Nova beside the chat, never in an outside app: a Markdown file in the Files pane
(the folder's tree, then the file in Read or Source), an HTML page in the page panel (Page or Source).

## Sub-features

- `fl-chip` a Markdown link to a file in the chat's folder becomes a chip (`page-ref-<ix>-<n>`).
- `fl-md` a Doc chip opens the Files pane on the folder with the file in Read (`md-read`); Read and Source switch
  (`md-mode-seg0`, `md-mode-seg1`).
- `fl-page` a Page chip opens the page beside the chat (`page-panel`, `page-panel-web`); Page and Source switch
  (`page-panel-mode-seg0`, `page-panel-mode-seg1`, `page-panel-source`).
- `fl-preview` a coding thread opens its folder's pages in its Preview (`preview-web`, `preview-page`, `pane-tabs`).

## How to get to it (user POV)

- Any chat whose answer links a file: a Pilot's DM, a New thread, a coding thread.

## Driving it with verify-nova

Preconditions:

- `--seed .claude/skills/verify-nova/fixtures/files` puts `launch-brief.md` and `pricing.html` in the chat's folder;
  `--reply .claude/skills/verify-nova/fixtures/files-reply.txt` makes the answer link both.
- `connect claude`, `pilot Ada` (seed).

- **Chips.** `type ...`, `send`, `wait page-ref-1-0`, `shot`. The answer with launch-brief.md (Doc) and pricing.html
  (Page).
- **Markdown.** `click page-ref-1-0`, `wait md-read`, `shot` light and dark: the Files pane, Agent Work's two files,
  Launch brief rendered. `click md-mode-seg1`, `shot`: line-numbered source.
- **Page.** `click page-ref-1-1`, `wait page-panel`, then Source and Page in both themes.
- **Whole journey.** `run .claude/skills/verify-nova/scripts/files.txt --run fl-1 --seed
  .claude/skills/verify-nova/fixtures/files --reply .claude/skills/verify-nova/fixtures/files-reply.txt`.

## Gotchas

- Fails on its point today (2026-12-02, Windows, 6480932): `click page-ref-1-1` with the Files pane open panics on
  the main thread (`RefCell already borrowed` in `async_context.rs:178`, from `nova_surfaces::webview::Web::new`,
  `webview.rs:96`, via `pages/surfaces/web.rs:148`); `wait` reports "the app crashed" after 25 of 39 steps. The
  Markdown half (shots 01 to 05) is good evidence.
- `shot` renders GPUI's own scene: the page panel's WebView2 (Windows) or WKWebView is a separate native window and is
  not in the PNG. Judging a page's legibility in dark needs an OS screenshot of the window.
- `page-ref-<ix>-<n>` carries the answer's index: 1 in a DM's first answer. A chip is not drawn when the same reply
  wrote the file, so seed the files rather than having the fake write them.
- The chat's folder is the run's `home/Documents/Agent Work` only with the debug-profile default-folder fix (#107);
  without it the pane opens on the person's real Documents and says it cannot read the file.
