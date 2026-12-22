# Using Nova

Nova runs AI Pilots on your own computers. A Pilot is an agent with a name, a memory and a job. It runs on a coding
agent's CLI (Claude Code, Codex or an ACP agent) and on your own plan with that provider. This page walks through the
app in the order you meet it.

New to Nova? Install it first: [INSTALL.md](INSTALL.md).

## First run and adding a provider

Nova opens on **New thread**. Choose **Add provider** to connect your first provider without importing projects,
or **Skip** to set up later in **Settings > Providers**. If you already use Nova elsewhere, choose
**Connect computer**. On the other computer use **Add a device** and **Copy link**, then paste the link
here. You can reply to a hosted thread without adding its provider on this computer.
Use **Settings > Providers > Add provider** for each additional provider.

To revisit setup, choose **Settings > General > Run setup again**. Choose **Manage providers** (or **Add provider**
if you have none) or **Review permissions** to open **Approvals**. **Skip** or **Esc** returns to General.
Opening setup keeps your threads, accounts and permissions. Projects are imported only when you choose **Import**.

If Claude Code or Codex has conversations in folders that still exist, Nova offers
**Bring in your work from Claude Code and Codex**. Uncheck any projects you want to leave out. The list starts
with up to 200 recent threads per provider. Choose **Load older threads** for more. Nova leaves the root folder,
your home folder and the CLI home folders unchecked. The sheet counts skipped transcripts over 32 MB.

If you start typing or switch views while Nova looks for projects, the sheet stays closed. Choose
**Set up Nova** or **Import your Claude Code and Codex threads** when you're ready.

Choose **Skip** to start fresh. You can return to **Settings > General > Project history** at any time.
Choose **Import projects** to scan again or check an import running in the background. Nova leaves out its
own sessions, its worktrees and threads you've already imported.

Choose **Undo** in the notification or **Undo import** beside the import in Settings to remove those copies.
Nova also removes any projects that import added if they have no other threads. Your folders, the original
transcripts and any new conversations you started stay in place.

Open a thread to read its messages, source and model. Nova keeps a local, read-only copy. **Continue in a new
thread** puts the last question and answer in an editable draft in the project. Review the text and choose a
model before sending.

A new computer starts with no providers. Choose **Settings > Providers > Add provider**, choose a provider and
finish connecting its account. Checking a CLI or refreshing its models leaves your list unchanged. If Nova already
has an account from an earlier automatic import, choose **Add** beside it to use it on this computer.

In **Settings > Providers**, open a provider row to manage accounts, models and CLI updates.
Nova checks the CLI for models in the background after you connect. If the list is empty,
check the sign-in on that computer and choose **Retry discovery**. When the CLI offers permission modes,
**Access for new threads** changes only that provider's starting mode. Changing access in an existing thread affects only that thread.
Automatic updates appear only for installations Nova can update.
Choose **Hide** beside a provider to take it out of Settings and the model pickers.
Your accounts, CLI and model preferences stay in place. Choose **Add provider** and then **Restore** to bring
it back. To keep the row and hide only its models, open the row and turn off **In the model picker**.

## Threads and channels

The sidebar holds your **Pilots**, **Channels**, **Threads** and **People**. **New** (Cmd-N on a Mac) starts a
**Thread** or a **Channel**.

**A thread** is one piece of work. Choose a project folder and where it runs: **This computer**, or **New worktree** to
keep the work on its own branch. The code pane beside the conversation has **Changes** (the diff), **Files**,
**Terminal**, **Preview**, **Browser** and **Pull request**. The model and its effort sit at the end of the chat box. While a Pilot works,
you see its steps as they happen, and they fold into one line when it's done.

**Pull request** shows the request a thread's agent opened: its title, branch into base, lines added and removed,
one word for whether it can merge (**Ready to merge**, **Checks failing**, **Waiting on checks**, **Conflicts**,
**Blocked**), each check with its page and, for a failing GitHub Actions job, the end of its log under **Log**, the
review decision, the unresolved comments with the file and line each points at, and who took part. It reads again on
its own while you look and stops once the request is merged or closed. You can open the request at any time by
selecting its title.

When the request is ready, **Merge** asks once: it names the base, the repository's merge method and the commit, with
**Delete the branch on GitHub** set the way the repository sets it. Confirming merges exactly that commit; if someone
pushed in between, GitHub refuses it. The panel then shows **Merging**, **Queued** (the repository's merge queue has
it), **Merged**, or **Merge refused** with GitHub's reason. Nova keeps the merge going when you close the panel, and
opening it again never sends a second one. If GitHub doesn't answer within 90 seconds, the panel says **Merge status
unknown**; **Refresh** checks. When the details can't be read, the panel says so with **Refresh**, and Merge waits for
a read that works. Forks merge on GitHub. **Merge on GitHub** opens the request in your browser instead.

**Watch this PR and fix** sends the thread's agent a failing check's log, a conflict or new review comments from people
with push access. It sends up to three follow-ups per commit and records each in its log. Turning it off cancels waiting
fixes. Forks are visible with auto-fix disabled. The watch never merges or force-pushes. It needs `gh` signed in (see
GitHub sign-in). When GitHub can't be read, nothing merges and the watch sends nothing.

**Browser** is where you watch the app you're building. **Run preview** starts the project's dev script (`dev`,
`preview` or `start` in `package.json`, or the one `.nova/preview.json` names) and opens its local address when the
server prints it; **Stop** ends it and everything it started. Switch the page between **Desktop**, **Tablet** and
**Phone** widths, and open **Console** to see the page's errors and failed loads; the pill counts them.

Ask a Pilot to show a project file or a published document right in the chat. **Expand** opens it beside the
conversation. PDFs open there, too. Use the arrow inside a document chip to preview it below the row of chips.
A project file reflects its contents when you open the chat. A published document keeps the version the Pilot showed.
For a document made of blocks, the preview shows the first 50 blocks and loads up to eight images automatically.
Choose **Load image** to see any other image in the preview.

Links in a reply show what they open. A GitHub pull request or issue reads as **PR #480** or **Issue #12** with the
GitHub mark, and a project file or folder shows its type's icon and its name, at the line the link names. Hover over or
tab to a link to see its whole address; copying the text gives back the address as the reply wrote it. A file outside
the project is greyed out and opens nothing, and a link whose words name a different site also shows the site it opens.

Tables in a reply read as rows and wrap their text to the reply's width. Short tables under headings that follow
one another, such as decisions and measurements, sit side by side when the reply is wide enough for both, and stack
when the pane is narrower or the app is zoomed in. A table wider than the reply scrolls inside it.

**Files** opens a file by its type, and so do a turn's changed files and its artifact chips: pictures (PNG, JPEG,
GIF, WebP, AVIF, BMP, ICO) fitted or at **100%** over a checkerboard, SVG drawings, PDFs with their pages, zoom and
search, films and sounds (MP4, WebM, MOV, MP3, WAV, Ogg, M4A) with their own controls, CSV and TSV tables, JSON as a
tree and JSON Lines a record a row, Markdown, and Jupyter notebooks with their outputs. **Preview** and **Source**
switch a drawing, table, JSON, Markdown or notebook to its text. In Files, Preview shows your unsaved edits. Switch
back to Source to keep editing or save. Tables show up to 100 columns, 100,000 data rows, 250,000 cells and 4,096
characters per cell. JSON Lines shows up to 2,000 records within the first 524,288 characters. Notebook previews
show up to 200 cells, 16 outputs per cell and 64 HTML frames in total. A notice tells you when the preview
is truncated. Previews open files up to 8 MB. A larger file or one with no preview shows its size.
Local files offer **Show in folder**. **Open with system app** is available only for recognized files that pass
the type and permission checks. A drawing appears as a picture, notebook HTML runs in a frame with scripts
disabled, and the PDF viewer blocks external links. A
thread another computer runs shows its files from that computer.

**Actions** in a coding thread's header lists the commands the project is worked with: its install, dev server,
tests, build and lint, found in `package.json` (through the package manager its lockfile names), `Cargo.toml`, a
Makefile or justfile, `pyproject.toml`, `go.mod`, Gradle or Maven. Click one and it runs in the **Terminal**, in a tab
beside the shell, with its output, whether it is running, succeeded or failed, and **Stop**. **Ctrl+Shift+B**
(**Cmd+Shift+B** on a Mac) runs the last one again. A project can list its own in a committed `.nova/actions.json`;
Nova shows such a command in full and asks before it first runs. One marked `runOnWorktreeCreate` sets up each new
worktree, and Pilots can list and run the same actions.

![A coding thread: the request, the Pilot's steps, and the diff of three changed files](images/thread.png#gh-light-mode-only)
![A coding thread: the request, the Pilot's steps, and the diff of three changed files](images/thread-dark.png#gh-dark-mode-only)

**A channel** is a conversation with Pilots and people. Add members from the header: **Add a Pilot or agent**, or
**Add people**. Type `@` in the chat box to mention a Pilot, a person or a device. A Pilot can hand part of the work to
another one: the work shows as a sub-thread under its message, with its replies.

![A channel: a person shares a plan, another asks the Lead Pilot to build it, and the Lead starts a sub-thread](images/channel.png#gh-light-mode-only)
![A channel: a person shares a plan, another asks the Lead Pilot to build it, and the Lead starts a sub-thread](images/channel-dark.png#gh-dark-mode-only)

In **Workspace**, choose **New Pilot**. Give it a name, pick its shape and color, and describe its job and limits
in up to 2,000 characters. Choose a model and effort from the agents on this computer. The greeting is local and
uses no model calls. You can message the Pilot immediately. It starts in the active project or a **Nova Workspace** folder in your home directory.
Use **Project folder** in Details or Edit to choose a folder on this computer. **Clear** restores automatic selection.
Right-click a Pilot and choose **Delete Pilot** to remove it even if its computer is asleep.

**Export team** beside it writes your Pilots, their channels and routines into one `.nova-team.json` file; **Import
team** reads one, shows every Pilot it brings before anything is written, and brings them in with their routines paused
and no access of their own (docs/TEAM-FILE.md).

## Routines

A routine is work a Pilot does on its own, such as triaging your inbox every morning. **Customize > Routines** lists
them. A row shows the routine's name, the Pilot that runs it, when it runs in plain words, its next run, and how the
last run ended: Done, Failed, Missed or **Needs you**. Click that state to open the run's thread. Each row has **Run
now**, **Edit** and a switch that turns it on or off. Click the row to see its last 20 runs, each with when it started,
what started it, how long it took and how it ended. Nova keeps the last 50 runs of each routine. While a run is
open, a question needs an answer or routines are paused for inactivity, the row shows what it is waiting for
in place of the next time.

**New routine** starts from a template or from a blank routine. The templates are Triage my inbox, Summarise
yesterday's pull requests, Fix failing checks on my pull requests, Update dependencies and Write standup notes. Choose
the Pilot that runs it, what it does, the project folder it works in, and when it runs: at a time on the days you pick,
every few minutes, or on an event such as a pull request's checks failing. A time follows this computer's time zone
unless you pick another one, and the editor names the zone in its summary. Each Pilot runs one routine.

Routines run while the app is open on this computer. When the computer was asleep or the app was closed at a routine's
time, **If the computer was asleep** decides what happens. **Run once when it wakes** runs it once, marked late.
**Skip it** records the time as missed. If you use **Run now** while Nova is about to start a scheduled run, Nova
drops the pending start. It also drops a start planned for instructions or a schedule you have since changed.

**With nobody watching** sets what a run may do. **Only look**, the default for a new routine, runs it read only, like
a Pilot set to **Read only**: it reads and reports and changes nothing. **Can make changes** runs it with the Pilot's
own access. If the Pilot is **Read only**, the row says **Only looks** and the editor disables **Can make changes**.
A routine saved before this choice existed now only looks, and its row says so until you save it: choose
**Can make changes** to give it its Pilot's access again. A routine that only looks runs on this computer, so a Pilot
that works on another computer takes only one that can make changes. Nova blocks direct and automatic sends when
the other computer cannot enforce the Pilot's approval words. If a Pilot moves elsewhere or becomes **Read only**
and can no longer run the routine, a scheduled attempt shows **Failed** with the reason. You can still turn the
routine off and edit it. To keep it read only, move the Pilot back to this computer before turning it on.

When a run asks a question, its row shows **Needs you**. You can **Decline** or open the thread. Choose **Allow**
for a yes-or-no question or **Answer** to pick or type a response in the thread. By default, unanswered questions
are declined after four hours.

**Allow** continues a live run or starts a new one after you reopen Nova. In both cases, the routine must be on.
If a run predates saved versions, its row explains why Nova cannot accept a yes. Nova checks that
the folder, schedule, access and Pilot settings (including model, instructions, memory and review) still match
the run that asked. An edit synced from elsewhere counts even if it was made offline before the run started.
Renaming the routine or changing how it handles missed runs keeps the answer valid.

## Approvals

New Pilots start at full autonomy (**Full access**). Your own runs default to full access too. In that mode,
Nova does not ask before pushing, deleting files or remote data, sending, publishing, paying, installing,
signing in or entering a secret on the person's behalf. The agent's own rules and hooks still apply.

Press **Shift+Tab** in the composer to choose a permission mode for the agent. For example, choose **Ask**
for Claude Code to review its requests to edit files or run commands.
When the agent asks for permission, **Approve** lets that call run once. **Decline** refuses it. **Stop** cancels the
turn and closes the card.

Some runs only read, and their agent is started so: a Pilot set to **Read only** in Settings > Pilots, a plan you have
not left yet, and a chat that is not a coding thread (it hands the change to a coding thread instead).

What still waits for you on a card in the conversation:

- A Pilot's own question to you: which option to take, or a plan waiting for your go-ahead.
- A step only you can take, such as signing in on a page it opened for you.
- Every step of a friend's run: a prompt from a friend's chat on your computer asks before each call, and never runs
  with your full autonomy.

A yes on a card covers that one call only. Nova keeps no "always allow" rules, so nothing you approved once runs later
without you. A side thread or reply thread stays in the workspace its chat was made in, and so does what it starts,
unless its own folder is one a workspace links; then it is in that workspace, until it is deleted and it goes back to its
chat's. One made on another of your computers is in its chat's workspace on this one too.

Under a finished turn, a quiet line says what the run did and whose it was: "your run", or "a friend's run" when a
friend's prompt started it on your computer. A team workspace's limits name the agents allowed there; which tools an
agent may use is that agent's own permission.

![An approval card asking to point two pages at the new domain, with Approve and Decline](images/approval.png#gh-light-mode-only)
![An approval card asking to point two pages at the new domain, with Approve and Decline](images/approval-dark.png#gh-dark-mode-only)

A workspace has no permission of its own either: **Settings > Workspaces** has no Permissions row and no Rules card,
and a chat's settings card offers no Permission control. A workspace or folder set to ask on an older version now
changes nothing. Waiting approvals also show in Home's **Needs you** card and as a dot on the sidebar row.

## Memory

Pilots keep notes as they work: what you prefer, how a project runs, what was decided. After each turn in a chat,
Nova also works out what is worth remembering from it: facts about you, how you want the Pilots to work, the project
and where things are. A fact changes when you say something new about it; the chat's own lines stay in the chat. A
fact only a Pilot said is marked unverified until you accept it. Open **Home > Memory** to see them.

![The Memory page: counts of notes, requests over the last 30 days, the latest searches and recent notes](images/memory.png#gh-light-mode-only)
![The Memory page: counts of notes, requests over the last 30 days, the latest searches and recent notes](images/memory-dark.png#gh-dark-mode-only)

- **Overview**, **Notes**, **Graph** and **Requests** show what is stored and what Pilots looked up.
- Notes are **Personal** (only you) or belong to a **Workspace**.
- On any note: **Pin**, move it between Personal and a workspace, or **Forget** it (with Undo).
- **New note** adds one of your own.
- Each Pilot's memory access is **Reads and adds**, **Reads only** or **Off**.
- Project and chat notes are scoped to that project or conversation. Personal preferences can follow you between workspaces.
- A connected memory source can search for relevant notes when enabled for the agent or Pilot. Its optional
  **Also save** setting sends new personal notes only. Notes from other people, workspaces, projects and chats
  stay out of that export, as do expired notes and notes marked local only.

## Your computers and your friends

<!-- computers: begin (every bold name here is a control in desktop/src: scripts/using-controls.test.mjs) -->
Open **Settings > Computers & Mesh** or **Command Center > Machines**. Nova Connect is one account for all your
computers: sign in once on each, and each sees the others' threads and can run new threads on them. The panel leads
with that one sign-in and one button. Everything else waits, closed, under **Other ways to connect**.

### A later computer

If Nova has learned an address from a linked computer, the panel asks **Use Nova Connect at** that address.
Check the address, then select **Sign in with GitHub** on that panel. Nova checks the server, saves the address
and starts sign-in. Opening the panel from your profile leaves the choice to you. **Not now** keeps the address
unused. Once signed in, this computer waits for **Allow** on your other computer.

### No address found

The panel asks which computer this is.

- **I already use Nova on another computer** opens a field for a link or an address. On your other computer,
  open **Settings > Computers & Mesh**, select **Add a device**, then **Copy link**. Paste the link here and
  select **Connect**. You can also enter your Nova Connect address or just its workers.dev subdomain.
  The address looks like `https://nova-connect.<your-subdomain>.workers.dev`.
- **This is my first computer**: select **Set up Nova Connect**. Cloudflare deploys it to your own free account. When
  it finishes, click Visit (top right) in Cloudflare, then Open in Nova. If Cloudflare says the name already exists, it
  is already set up: connect to it as above instead of renaming it, which would make a second, separate one.

Nova checks every address before it saves it and says why when it refuses one. It never changes the address while this
computer is signed in, while it cannot check whether it is, or while `SEQUENCE_ID_URL` is set. For GitHub sign-in,
select **Copy code and open GitHub** and paste the code there; Nova checks for approval by itself. The first person to
sign in owns that Nova Connect. Use the same one and the same account on each computer.

### Allow, and what it unlocks

On a computer already in your account, **Add a device** shows a link for ten minutes
and one use. Open it on the new computer: Nova asks to use that Nova Connect, signs in, sends the link, and your other
computer asks **Allow**. **Show as QR code** shows the same link for a computer with a camera. A new computer already
signed in and waiting asks **Join** that address with this invite instead; if the link does not open Nova, paste it
into **Join** there. A computer already linked through pairing or GitHub also needs just **Allow**.
Temporary SSH access does not count. For any other waiting computer, use the code it shows,
type it and select **Admit**. After **Allow**, the computer that allowed says the new one is in your account and that
its threads appear in the sidebar. The new computer says once that it joined, with how many threads arrived.
**Dismiss** leaves a request in Machines. **Revoke** ends an active computer's access after confirmation.
**Remote jobs** appear under Machines once one runs on another computer.

### Your phone, or any browser

1. Open **Settings > Phone and computers** and select **Add a device**.
2. Point the phone's camera at the code. Check the six digits on both screens and press **Allow** on the computer.

Read threads as they run, answer an agent's question, reply, stop a turn, start a thread and see your usage. There is no
account to make and nothing to install. To keep Nova beside your other apps, use the browser's "Add to Home Screen". An
iPhone keeps that copy apart from the browser, so select **Copy link** in Settings and paste it there once.

Your computer runs everything, so it has to be awake and online. Closing Nova's window is fine. The connection is
encrypted between the phone and the computer. A public relay passes the traffic and cannot read it, though it sees both
IP addresses. With a phone connected, an agent's question waits for you up to 12 hours after you close every window;
without one it is declined as soon as the last window closes. A code works once, for 10 minutes. Remove a device in
**Settings > Phone and computers** and it is cut off at once. To add another computer on the phone, tap the computer's name at the top. Settings, accounts and terminals stay on the
computer.

### Your other computer, in its own window

1. On the computer to open, go to **Settings > Phone and computers** and select **Add a device**. Copy the link.
2. On the one in front of you, paste it on the same page and select **Connect to a computer**.
3. Compare the digits on both computers. If they match, select **Digits match** here and **Allow** there.
4. Select **Open** beside its name, or press Ctrl+K (Cmd+K on a Mac) and type "Open" and the name.

A window titled with that computer's name opens. It is Nova as it runs there, with its threads, files, changes and
terminals live. Paste the link once: afterwards only the name is needed. There is no account.

Both computers gain full control of Nova, including files and terminals. Use this only
between computers of your own.

Your computers share one list of devices. A computer you allow on one of them is linked with the others too, in both
directions, and a phone you allow on one can use them all. The card names them before you press **Allow**. If you cancel
while you compare digits, neither computer keeps the other, and access from other devices stays on or off as it was.

The link works once and expires after 10 minutes. To end access, go to **Settings > Phone and computers** on any of your
computers and select **Remove**. The device is removed on all of them, together with the devices it brought in, and any
unused link is cancelled. A computer that is asleep is told when it is back, and the page names it until then. A removed
device does not come back by itself: to use it again, link it with each of your computers.
Removal closes the connection, shells, project actions and preview. It cannot undo other work or changes that computer made. Keep Nova open until the removal is saved.

Both computers have to be awake and online, and neither keeps the other's threads or files. When the connection drops, the
window says so and comes back by itself; a message that got no answer is never sent twice, so check the thread before you
send it again. Closing Nova's main window closes these windows too.

Some things belong to the screen you sit at, so they are off in such a window and say so: choosing or dropping a folder or
a file, opening a file in another app, the built-in browser and local web previews, app updates, signing in to accounts, and the
phone and computers page itself. Do those on that computer. Pasting a picture works.

### Other ways to connect

- **Link computer**: link two of your computers directly, with no account. Copy the pairing code on one and paste it
  into **Code from your other computer** on the other, then **Check** and **Link**. The first computer then asks
  **Allow** with a pairing number: allow only if the second computer shows the same number, then select **Confirm**
  there. A code works once, for 10 minutes. A computer that typed your code opens this fold by itself.
- **Another account server**: type the address of an account server of your own, without the check above;
  `SEQUENCE_ID_URL` overrides it. A different address signs this computer out of the old one. **Clear** removes it.
- **Headless server**: set `SEQUENCE_ID_URL` and run `seq-bridge connect` on the server. Keep it running while you
  use it. By default it offers the built-in providers it detects. To limit the session, use a comma-separated
  list of provider IDs, for example `seq-bridge connect --providers codex,claude`. Restart with a different
  list to change it. Install and sign in to the CLIs on the computer that will run the work.

For a new thread, choose the project, then select the computer that should run it. The project list shows each
Git repository open in Nova on this computer or on a linked computer once. A repository open only on another
computer starts there. A computer without a checkout says **Open this repo there first**. The checkout folders can
have different names and paths. If that computer has several matching checkouts, pick the folder you want. On this
computer the one you used last is chosen first. A fork with the same name stays separate and shows its owner.
Without a Git remote, choosing another computer uses its work folder.

Each sidebar row shows the project and the name and icon of the computer that runs the thread.
Click the project icon to change the display name, color or pattern on all linked computers. The display name
leaves the folder name unchanged. Folders such as `Nova` and `nova` on different computers group together
when the name identifies one project. Different Git remotes stay separate.
If that computer is offline, the row says **offline**. Open **Files** for the folder.
To group threads within Pinned, Active and Settled, turn on **Thread options > Group by project**.

### Replying from another computer

Update both computers and keep the computer that owns the thread online. Open a synced thread to follow its
reply and commands live. Click **Steps** or a work row to fold the history. The current command stays visible.
If a computer looks offline, open **Settings > Computers & Mesh** and choose **Refresh computers**.

- Send a message. The original computer runs it in the thread’s project folder, with its provider account,
  permissions, model and effort. You can reply without installing that provider here.
- To switch providers or change the model, open the model picker in the message box. Choose a provider,
  model and effort offered by the computer running the thread. Your next message applies that choice to this thread. Other threads and
  new-thread defaults stay as they were. If the model list hasn’t arrived, you can still send with the saved choice.
- To use a subagent, name a linked computer in the prompt. Try “Have a Codex subagent on Desk
  check the tests.” The agent can delegate there. That computer checks the model and uses its own account and
  work folder. The answer comes back to this thread. A guest or read-only run cannot delegate to another computer.
- Nova refuses the request if the saved model or folder is unavailable, the provider
  is no longer offered, or the repository no longer matches. Choose an available model or check the project on its computer.
  Continue worktree threads on their own computer.

For requests without a project, open **Command Center > Machines** on the computer that will run them. Under
**This computer**, select **Choose work folder** or **Change work folder**. All linked computers can see this path.

Select **Continue on…** in a thread or right-click its sidebar row to copy the conversation to another online
computer. The original stays here. Files, git changes and provider sessions stay on the source computer.
In a linked copy, **Files** shows how many dev actions Nova is running in the folder on the other computer.
Use **Refresh** to check again. This count excludes processes started separately in a terminal or with Run preview.
An unavailable reading means Nova could not check the owner.

In a remote thread, open an HTTP localhost link with a port from 1024 to 65535 to preview it beside the chat.
<!-- computers: end -->

**Team** holds a workspace's people, their roles and its invites. Open the workspace switcher at the top of the
sidebar and choose the workspace's name, or **Invite people** to open Team with your friends to pick from.

**Add friends** on the **People** page. First accept the notice: chats you host run on your own plan, and people you
let in can use your agents. Then **Add friend**, or **Create a code** for a friend to type. Requests wait under
**Needs you**.

When you **Add people** to a chat, Nova asks you for each tool call of their prompts, a read and a shell command
included, and a yes covers that one call. There is no mode to pick for them. Nova does not read the command to decide.

**Copy guest link** lets one person in for 24 hours, and their prompts wait for your OK.

## GitHub sign-in

Signing in to the GitHub connector uses GitHub's device flow. Nova keeps the token in your OS credential store.
This sign-in is separate from signing in to your Nova Connect server.

Under **Customize > Connectors > GitHub**, choose **Sign in with GitHub**, then
**Copy code and open GitHub**, and approve it there; Nova connects as soon as you do. Already signed in, the
button reads **Connect with GitHub** and connects in one click. There is no token to create or paste. If you would rather
use a token of your own, open **Use an access token instead**.

**Settings > Source control** shows git and the GitHub CLI (`gh`) on this computer. **Sign in** there runs
`gh auth login`, which Pilots use for pull requests. It also sets the branch prefix for worktrees.

## Updates

Open **Settings > General** to see the installed version and choose **Check for updates**. Nova also checks
at startup, every four hours and when you return to the window at least 15 minutes after the last check.
When a release is available, select the cloud button above Usage in the sidebar to see the version and release notes.

Choose **Update this computer** to install it. Nova verifies the download, restarts and reopens your thread.
Closing the update window leaves your current version installed.

If other linked computers are online, **Update all online machines** asks those computers to update.
You can follow their progress in the window. Use **Update this computer** separately for the computer
you’re on.

## Usage by account

Each ring on the **Usage** button uses its provider's colour and shows the lowest percentage left across that
plan's windows. If more than three plans report, the three with the least left appear on the button.

Hover over the rings or focus them with the keyboard to see every reporting account, its plan, and the time of
the last reading. Each window shows how much is left, its pace and when it resets, where available. Click the
rings to keep the card open. Click again, click outside or press **Escape** to close it. Choose **Open Usage**
for the full breakdown.

In **Command Center > Usage**, choose **Tokens**, then **Account** under **Breakdown**. Pick the past 24 hours
or 7, 30 or 90 days. The table ranks accounts by tokens processed on this computer. Removing an account or
turning off its provider excludes its usage from the table and the totals.

**Capability and price**, also under **Tokens**, compares models by published score and API list price. Larger
marks are the models you used more in the chosen period, small grey dots are models you did not use, and the dotted
line joins the models no other beats on both price and score. Hover over a mark, or focus it and use the arrow keys,
for its numbers. These are standard list prices for comparison, not what your plan charges you; long prompts can cost more. Scores are the
[Epoch Capabilities Index](https://epoch.ai/eci) by Epoch AI (CC BY 4.0), stored in the app with their date. A model
with no list price or no score is not plotted, and the page says how many were left out.

A new private account starts with no usage, even if you reuse a name. When you add the CLI's own profile
again, Nova restores usage it can trace to that profile on this computer. That history can span several
sign-ins if you switched accounts inside the CLI.

The API estimate includes only tokens with a known price. A partial estimate lists how many tokens are unpriced.
**Unpriced** means Nova has no price for any of that account's usage in the range.

## Settings

Open Settings from the gear at the bottom of the rail, or from your picture under it. **Edit profile** in that menu
opens **General** at your profile.

| Page | What it holds |
|---|---|
| **General** | Your display name, local photo and pixel portrait, setup, the workspace and favorite models |
| **Appearance** | Theme, motion and how diffs read |
| **Providers** | Accounts, the model menu, CLI updates and failover between providers |
| **Computers & Mesh** | Your linked computers |
| **Approvals** | The permission mode for new threads and when Nova asks |
| **Pilots** | Your workspace's Pilots |
| **Keybinds** | Keyboard shortcuts |

A photo is a PNG, JPEG or WebP picture under 16 MB. Nova crops it to a square and keeps a small copy, so the file you
picked is not stored. In **General > Profile**, choose **Purple** or **Black** for your pixel portrait.
Linked computers share your display name and portrait choice. Clearing your display name clears it on the other
computers too. Peer chats use the shared name until you clear it, then return to each computer’s own peer name.
Names with a slash or backslash or starting with `data:` stay on this desktop. Other computers can still change
your portrait, but your local name stays until you change or clear it here. If an older version used that name
in peer chats and no previous peer name is saved, Nova uses **Me**. Your photo stays on the computer where you chose it.
Your photo takes priority until you remove it. Without a photo or a choice, Nova shows your display name’s first
letter or, if you have no display name, the purple portrait.

## Where your data lives

Chats, notes and settings are kept in a local database on your computer, and your sign-ins stay with each CLI. To remove it all, see [INSTALL.md](INSTALL.md#start-over-or-uninstall).
