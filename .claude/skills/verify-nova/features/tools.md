# Tools and connectors

Settings > Tools is where a person sees what their agents and Pilots can use: the built-in tools (the browser,
computer use), Connectors (MCP servers and accounts such as GitHub), and the button that adds a server.

## Sub-features

- `tools-page` shows Settings > Tools with its tabs and the Connectors section.
- `tools-add-server` opens the add-a-server card from Add.
- `tools-builtin` shows the built-in browser and computer use, each with its own settings.
- `tools-grant` shows what a connected account lets the agents do, and disconnects it.
- `tools-web-search` shows the Web search row (Firecrawl): its line, and the cost said under it until it is connected.

## How to get to it (user POV)

- Settings > Tools (`open settings:tools`), from the sidebar's Settings or the Settings nav.
- Settings > Tools > Browser (`open settings:tools/browser`).

## Driving it with verify-nova

Preconditions:

- None beyond the baseline: a fresh world has no connector connected.

- **Page.** `open settings:tools`, `wait tools-connectors`, `wait 300`, `shot 01-tools-light`, `theme dark`,
  `wait 300`, `shot 02-tools-dark`. Settings opens as a sheet on Tools (its Tools & MCP and Plugins tabs): the filters All, Connected,
  MCP and Built in, a search field, Add MCP server, Connectors listing GitHub, Gmail, Google Drive, Google Calendar,
  Slack, Linear, Supermemory and Notion, each with Connect, and Built in with Browser ("Needs Chrome or Edge").
- **Add a server.** `theme light`, `click add-mcp`, `wait mcp-add-card`, `wait 300`, `shot 03-add-server-light`,
  `theme dark`, `wait 300`, `shot 04-add-server-dark`. The Add MCP server dialog opens on its first of three steps
  (Server, Connection, Secrets): a Name field and Command or URL, with Next disabled until a name is typed.
- **Whole journey.** `run .claude/skills/verify-nova/scripts/tools.txt --run tools-1`: exit 0, four shots.
- **Gmail into memory.** `run .claude/skills/verify-nova/scripts/gmail-import.txt --run gmail-1`: Add MCP server with the
  command `fake-gmail-mcp` (on every run's PATH: `tests/fixtures/fake-mcp/gmail.mjs`, a made-up mailbox), then Import's
  From Gmail card: Clients and Last 30 days count 4 mails, Import adds 4 unverified notes from Gmail, and Memory's
  Requests shows one row: You, Imported, 4 notes, Gmail. Exit 0, 13 shots.
- **Web search.** `run .claude/skills/verify-nova/scripts/web-search.txt --run ws-1`: the search field narrows Tools
  to Web search ("Pilots search and read the web with Firecrawl.", Connect) with its cost line under it ("A search can
  cost more than 2 of its free credits."). Exit 0, two shots. Connected, waiting for a sign-in and out of credits are
  scenes `614wc`, `614ws` and `614wx`; the allowlist, the key address and the credit words are proved by the tests in
  `crates/core/tests/web_search.rs` and `crates/seq-shell/src/connectors_web_search_tests.rs`.

## Gotchas

- The Gmail journey picks `choice-menu-import-gmail-label-opt1`, which is Clients only because the fake mailbox
  (`tests/fixtures/fake-mcp/gmail.mjs`) lists it first; change both together.
- A debug profile never sees the person's own Chrome; `chrome off` and `chrome on` stage an installed Chrome with
  remote debugging off or listening, for the browser rows.
- Adding a real server would start a real process: drive the card to its form and stop, or point it at
  `tests/fixtures/fake-bins/fake-mcp-stdio` when a journey must connect.
- The Built in filter shows only when this computer has a built-in tool to list; a run on a machine without one has
  three filters.
- Slack, Gmail and Drive connect through the person's own agent, not a token Nova holds.
- Secrets typed into the card go to the run's `test-only-vault`, never the OS store; still type made-up values only.
- Connect on Web search (and on any catalogue row that signs in over HTTP) starts its real sign-in at once, even on a
  debug profile: never click it in a run. A turn that searches through the row needs its address pointed at a loopback
  fake, which the app does not offer.
