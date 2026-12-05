# Using Nova

Nova runs AI Pilots on your own computers. A Pilot is an agent with a name, a memory and a job. It runs on a coding
agent's CLI (Claude Code, Codex or an ACP agent) and on your own plan with that provider. This page walks through the
app in the order you meet it.

New to Nova? Install it first: [INSTALL.md](INSTALL.md).

## First run and adding a provider

The first screen asks **What do you want to do first?**: **Start coding**, **Hire a Pilot** or **Set up your team**.
It only picks your first screen; everything stays one tap away.

![Pick a provider: Anthropic, OpenAI, Antigravity and xAI, with Continue, Try a demo and Skip](images/first-run.png#gh-light-mode-only)
![Pick a provider: Anthropic, OpenAI, Antigravity and xAI, with Continue, Try a demo and Skip](images/first-run-dark.png#gh-dark-mode-only)

Then **Pick a provider**. Your first Pilot runs on it. Each tile shows whether the CLI is signed in, signed out or not
installed, and the main button follows:

- **Install** installs the CLI (with winget, Homebrew or npm).
- **Sign in** runs the CLI's own login, in a Terminal window on a Mac or a console on Windows. Nova never sees your
  password or token.
- **Get** opens the provider's install page when Nova can't install the CLI itself.
- **Continue** makes your first Pilot and opens a chat with it.

**Try a demo** opens a sample thread where nothing runs. **Skip** goes straight to the app. Without a provider, the
chat box offers **Connect a provider**.

Add more providers later in **Settings > Providers**: **Accounts** for sign-ins, **Model menu** for the models you see,
and **Coding apps** to add an ACP agent from the list or your own program.

## Threads and channels

The sidebar holds your **Pilots**, **Channels**, **Threads** and **People**. **New** (Cmd-N on a Mac) starts a
**Thread** or a **Channel**.

**A thread** is one piece of work. Choose a project folder and where it runs: **This computer**, or **New worktree** to
keep the work on its own branch. The code pane beside the conversation has **Changes** (the diff), **Files**,
**Terminal**, **Preview** and **Browser**. The model and its effort sit at the end of the chat box. While a Pilot works,
you see its steps as they happen, and they fold into one line when it's done.

![A coding thread: the request, the Pilot's steps, and the diff of three changed files](images/thread.png#gh-light-mode-only)
![A coding thread: the request, the Pilot's steps, and the diff of three changed files](images/thread-dark.png#gh-dark-mode-only)

**A channel** is a conversation with Pilots and people. Add members from the header: **Add a Pilot or agent**, or
**Add people**. Type `@` in the chat box to mention a Pilot, a person or a device. A Pilot can hand part of the work to
another one: the work shows as a sub-thread under its message, with its replies.

![A channel: a person shares a plan, another asks the Lead Pilot to build it, and the Lead starts a sub-thread](images/channel.png#gh-light-mode-only)
![A channel: a person shares a plan, another asks the Lead Pilot to build it, and the Lead starts a sub-thread](images/channel-dark.png#gh-dark-mode-only)

Make a new Pilot in **Settings > Pilots > New Pilot**: give it a name, a job, a model and how much it may do on its own.
**Export team** beside it writes your Pilots, their channels and routines into one `.nova-team.json` file; **Import
team** reads one, shows every Pilot it brings before anything is written, and brings them in with their routines paused
and no access of their own (docs/TEAM-FILE.md).

## Approvals

New Pilots start at full autonomy (**Full access**). How much a Pilot asks you comes down to three things:

- **Full access** never asks, whatever the step: pushing, deleting files or remote data, sending, publishing, paying,
  installing, signing in or entering a secret on the person's behalf. It works like Claude Code's bypass permissions.
  Every step it takes on its own is logged in the chat.
- **Ask first** asks before it acts. A card waits in the conversation with **Allow**, **Always allow** and **Deny**.
- **Always allow** on a card means that call is never asked again, after a restart too, for the Pilot that asked or,
  if you pick **Every Pilot** on the card, for every Pilot and agent, new ones included. You can see and remove what
  you allowed in **Settings > Security** under **Always allowed**; a card that says a yes covers that call only (a
  request from another computer, a read of a key or saved login, a workspace whose mode or limits are below Full
  access) offers no Always allow.

A Pilot on Full access has no guardrails: the words under **Always ask before** on a Pilot and the actions under **Ask
before** do not apply to it and are not shown for it, and what you saved there applies again once it leaves Full
access. A team workspace's admin policy can still cap that workspace's runs (a personal workspace has none). A chat's
side threads and reply threads stay in the workspace the chat was made in, and so do what they start, unless their own
folder is one a workspace links; then they are in that workspace, until it is deleted and they go back to their chat's.
One made on another of your computers is in its chat's workspace on this one too. A prompt from another person's
computer or a friend's chat never runs with your full autonomy; it follows what you chose when you added them. A Pilot's
own question to you (which option to take, a plan waiting for your go-ahead, or a sign-in page it opened for you to sign
in yourself) is a question, not a permission, and still waits for you.

![An approval card asking to point two pages at the new domain, with Approve and Decline](images/approval.png#gh-light-mode-only)
![An approval card asking to point two pages at the new domain, with Approve and Decline](images/approval-dark.png#gh-dark-mode-only)

A chat's access level, picked under **Access** in the model menu, works the same way. New chats start at **Full
access**. The levels depend on the agent:

| Level | What it does |
|---|---|
| **Full access** | Everything. Nothing asks. |
| **Auto** | Auto asks before it deletes, pushes, publishes, sends email, goes online, runs a command it does not know, calls a connector, edits outside the folder or uses your screen. |
| **Accept edits** | Edits in the project folder. Commands ask. |
| **Plan** / **Read only** | Reading and planning. Any change asks. |

A Pilot's own permission (Full access, Auto, Ask first or Read only) is set in **Settings > Pilots**. Home's **Pilots
decide** switch puts every Pilot's default on Full access; while it is on, every Pilot acts on its own, one set to Ask
first included. Waiting approvals also show in Home's **Needs you** card and as a dot on the sidebar row. Your saved
rules are listed in **Settings > Security** under **Always allowed**, where you can remove any of them.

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

## Your computers and your friends

**Link your computers** in **Settings > Devices > Add**. Choose **Link a computer**, then either paste the code or
`sequence://join` link from the other computer, or pick **Show my code instead** and type it there. Before the link is
made, both computers show six groups of characters. Check that they match. **Link a server** links a machine over SSH.
A linked computer can run Pilots and work, and its row shows whether it is connected.

Signing in to the same GitHub account (**Settings > Profile > GitHub**) links your computers too, with nothing to type.
Each of your other computers then says once that the new one joined, with **Remove**. A computer you removed does not
link again on its own: its Devices page says which computer removed it, with **Ask to link again** when it is signed in
to GitHub (on a server, type `link`). Then say yes on one of your other computers.

![The Add a computer sheet: Link a computer or Link a server, a field for the code, Connect and Cancel](images/devices.png#gh-light-mode-only)
![The Add a computer sheet: Link a computer or Link a server, a field for the code, Connect and Cancel](images/devices-dark.png#gh-dark-mode-only)

**Team** holds a workspace's people, their roles and its invites. Open the workspace switcher at the top of the
sidebar and choose the workspace's name, or **Invite people** to open Team with your friends to pick from.

**Add friends** on the **People** page. First accept the notice: chats you host run on your own plan, and people you
let in can use your agents. Then **Add friend**, or **Create a code** for a friend to type. Requests wait under
**Needs you**.

When you **Add people** to a chat, you choose what their prompts may do on your agents:

- **Ask** (the default for people you add): each of their prompts waits for your yes on every change.
- **Auto**: Auto asks before it deletes, pushes, publishes, sends email, goes online, runs a command it does not know, calls a connector, edits outside the folder or uses your screen.
- **Skip**: everything runs, except what always stays denied for a run from another computer.

**Copy guest link** lets one person in for 24 hours, and their prompts wait for your OK.

## GitHub sign-in

**Settings > Profile > GitHub > Sign in** signs you in with GitHub's device flow. Choose **Copy code and open GitHub**
and enter the code on GitHub. The token is kept only in your OS credential store. With it, your computers signed in to
the same account link to each other, friends can find you by your GitHub name, and you can use your GitHub name and
picture.

**Settings > Source control** shows git and the GitHub CLI (`gh`) on this computer. **Sign in** there runs
`gh auth login`, which Pilots use for pull requests. It also sets the branch prefix for worktrees.

## Updates

Nova checks for a new release shortly after it starts and then every few hours, while **Check automatically** is on.
When one is out you see **Nova X is available** with **Update** and **Later**. Once it has downloaded, **Restart now**
installs it. Every download is checked against its SHA-256.

![Settings, General: Startup, Confirmations, and Updates with 0.3.0 available, an Update button and the Version picker](images/settings-updates.png#gh-light-mode-only)
![Settings, General: Startup, Confirmations, and Updates with 0.3.0 available, an Update button and the Version picker](images/settings-updates-dark.png#gh-dark-mode-only)

**Settings > General > Updates** shows your version, **Check now**, the notes for what is new, and a **Version**
picker. Picking an older version asks before it goes back.

## Settings

Open Settings from the gear at the bottom of the sidebar.

| Page | What it holds |
|---|---|
| **Overview** | Your profile and the theme |
| **General** | Startup, confirmations, updates and importing your setup |
| **Appearance** | Theme, text size and accent |
| **Chats** | The model and permissions for new chats, and archived chats |
| **Notifications** | What to be told about, and quiet hours |
| **Shortcuts** | Key bindings |
| **Voice** | Voice input |
| **Profile** | Your name, picture and GitHub |
| **Source control** | git, `gh` and worktree branches |
| **Import** | Past sessions and files from your agent CLIs |
| **Pilots** | Your Pilots: permission, model and spend limit |
| **Providers** | Accounts, the model menu and coding apps |
| **Tools** | MCP tools and plugins |
| **Routines** | Work that runs on a schedule |
| **Security** | Data, keys, sandbox permissions and your Always allowed rules |
| **Usage** | Tokens and spend over time |
| **Workspaces** | Settings per workspace |
| **Devices** | Your linked computers and sandboxes |

## Where your data lives

Chats, notes and settings are kept in a local database on your computer, and your sign-ins stay with each CLI. To remove it all, see [INSTALL.md](INSTALL.md#start-over-or-uninstall).
