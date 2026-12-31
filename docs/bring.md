# Bring sessions over

The window asks for Get::Sessions. Got::Sessions gives one row per maker and native id, newest first.
A row has a stable Nova thread id, title, folder, start and end in milliseconds, model, source (T3 or
the maker) and a reason when it cannot fork. Omit native ids Nova already uses, including helpers.
The unknown count stays zero until import. The list also reports
unreadable sources and unsupported makers. Act::Bring takes the maker and native id. Open the row's
thread on success, including when it was brought before. Repeat the act for each selection.

Only a request starts discovery. Walk session directories under the host's home, without following
links. Cache summaries by file stamp in memory. Sample the first 64 KiB and last 16 KiB of plain logs.
Compressed logs only give a prefix. Details outside these windows may be missing in the list.
On approval check the identity and folder again. Stream up to the length at import and report
unrecognised or broken records in the thread.
T3's local SQLite database supplies titles and project folders by native id, never transcript text.
An agent uses use_tool with tool bring. A person must approve access. No source path comes from the
caller and no import needs a running agent or a network connection.

One store transaction creates or reuses the project, writes the thread and its paged history, and
records how far the maker already knows the conversation. Keep human and assistant text and short
completed calls with their targets. Prefer Codex message events and omit Claude's internal messages.
Treat material from outside as foreign. Leave raw arguments, output, attachments and credentials
behind. A missing project folder leaves a readable thread with an explanation.

Claude Code forks with --resume and --fork-session. Codex uses thread/fork. Replace the pending fork
with the new id only on success. A failed fork must never fall back to continuing the source.
OMP has local session logs and switch_session. Grok Build has local updates. Loading an ACP session
can change the original, so where there is no verified independent fork, offer reading only.
Antigravity and Devin have no verified portable transcript and fork path in these drivers. Say so
in the list. No maker's sign-in storage or T3 provider directories are inputs.
