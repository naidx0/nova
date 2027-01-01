# Nova

One quiet window for all your work with agents: Claude Code, Codex, Antigravity, Grok Build, Devin, OMP and OpenCode, side by side, on the plans you already have. A native app for macOS and Windows, written in Rust. Free and open source.

![Nova with six sessions: an agent changed two files, three helpers look at what else could go wrong, and the changes stand beside the talk](docs/nova.png)

> **Nova is an early beta.** We use it every day, and it still has rough edges. [Tell us what broke](https://github.com/naidx0/nova/issues/new).

## Install

**Mac** with Apple silicon, macOS 13 or later. Paste this into Terminal:

```sh
curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install.sh | sh
```

**Windows** 10 or 11, 64 bits. Paste this into PowerShell:

```powershell
irm https://github.com/naidx0/nova/releases/latest/download/install.ps1 | iex
```

**A Linux server** or a spare computer, without a window. You work in it from Nova on your own computer: [how that goes](docs/server.md).

```sh
curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install-server.sh | sh
```

No administrator and no account. The line fetches one file, checks its sum and opens Nova. New versions come by themselves; Settings, General, Computers turns that off.

You can also fetch `Nova.dmg` or `Nova.exe` from the [latest release](https://github.com/naidx0/nova/releases/latest). Nova is not signed by Apple or Microsoft yet, so your computer warns you about a file from the browser. The line above avoids that.

## The first minute

1. Nova finds the agents that are on your computer. If one is there and signed in, you can write at once.
2. If there is none, choose the plan you have. Nova installs that maker's own program, and you sign in on that maker's own page.
3. Say what to do. A folder to work in can come later.

### Set up another computer

Open **Connections** and choose **Set up**. When you first start Nova, you can also choose **Set up this computer** on a new tab.

- On your first computer, open **Connections** and press **Add a computer**. On the new one choose **I have Nova on another computer** and enter the link and six digits. Only pair computers you trust.
- Choose **New session on** the paired computer to use its agents and installed plugins there. Keep it online. For a separate connection, choose **Sign in here too** on a supported service and approve it on this computer.
- **Connections** then shows what works here, what needs the other computer and what needs a sign-in here. Choose **Sign in to all** there, or on the first page after pairing, to go through what is missing one after the other. You can skip one or stop at any time. Between your computers go your sessions, what you write, what your agents answer, and the names and results of what works there. The cookies, keys and sign-ins that a computer has saved stay on it, and so do its passwords, unless you give them to another of your computers yourself.
- **From** your other computer: Nova shows how many website passwords are saved there. Press **Bring over**, and on that computer choose which ones go and press **Give**. Windows Hello or Touch ID asks for you there, if it is set up. They are sealed on the way, so that only the window that asked can open them. A computer that you remove later keeps the passwords it got: change them at their sites if you lost it.
- **A plugin** shows what a local plugin contains. Choose what to install. Pairing does not copy programs or their sign-ins.
- **Chrome**, **Edge** or another browser that is here: the first press shows how many bookmarks and sites it has, the second brings them. **Bring over everything** does that for all of them. Cookies and active sign-ins stay in your browser, so sites ask you to sign in again. To use a website where you're already signed in, choose **Open in your browser** from the page menu.
- **Passwords** copies the address of your browser's own export page. Paste it there and download the file. While that line is open Nova looks for the new file in Downloads and offers to bring it in. If Nova may not look there, press **Choose the file**. Anyone who can read the file can read its passwords, so Nova asks to throw it away until you do or press **Keep it**.
- **On a Mac, sign-ins too.** Turn on **Bring sign-ins from other browsers** in the settings (on trial). The line is then **Passwords and sign-ins**, and both come straight out of the browser you choose. macOS asks you once, and nothing is read before you allow it. You are signed in at the same sites in Nova, and your agents can use that as you set it. Until you close Nova, **Undo** takes it out again, but not what you changed or signed in to yourself since then. Some sites, Google first, may still ask you to sign in.

## What is in it

- **Every agent in one place.** Sessions with seven agents, tabs and split panes, helpers that work for a session and report back.
- **You say what they may do.** Ask before commands, Auto, or Bypass: once for all of them, or for a single session. In Auto it is up to each agent what it asks about, so begin with the first. What you allowed in an agent's own settings still runs without a question.
- **A browser that you share with them.** You sign in to a site once and stay signed in. An agent asks before it uses that.
- **A canvas** on which you and an agent draw together.
- **An inbox** for mail, messages, tickets and what your agents ask you.
- **Routines** that run by themselves at the time you say. Where you let one read pages as you, it only reads. A link in letters that Nova cannot read is known by its address alone.
- **Other programs on your computer** can start sessions, if you let them: an editor, a script or a shortcut. Settings, General, Agents, More opens that and shows what each one did last. `new --help` after the name of the program says how.
- **Your limits and your usage** for each plan, and your other computers and your phone.
- **A plan that is used up stops nothing.** Another account or another agent goes on with the talk at one press, or each time by itself once you choose that.

### Comparing models

Open the model picker to compare your signed-in models on the [Artificial Analysis Intelligence Index](https://artificialanalysis.ai/leaderboards/models).
The chart plots index points against benchmark cost in USD per task. That cost is independent of your subscription.
Drag the effort slider to preview your choice. Other models use their last effort or their default. Missing results stay blank.
Nova reads your own snapshot offline from `window/intelligence.csv` in its data folder at startup.
Use a UTF-8 header followed by one row per measurement in the order `row,model,effort,index,usd_per_task`.
Use the model version and the effort name the agent offers. Leave effort blank for models with no effort control.
Without a valid snapshot, Nova keeps using your custom `window/comparison.csv` if present.

## What does not work well yet

- Nova is not signed. See above.
- Pages use the web engine of your system: WebKit on a Mac, WebView2 on Windows. Passkeys do not work in them yet.
- Intel Macs are not supported, and on Linux there is no window.

## Your data

Nova has no server of its own that sees your work, and it sends no usage data. Your sessions lie in a folder on your computer, passwords in the store of your system. Where Windows Hello or Touch ID is set up, they are locked with it and open until the computer locks or sleeps, or Nova ends. Save the recovery code that Nova offers under Websites: it opens them on the same computer after Windows Hello was reset, or when Touch ID no longer does. What you write to an agent goes to the maker of that agent, as it does without Nova. Nova asks GitHub whether there is a new version.

To take Nova off, open Settings, General, Computers, More, and choose "Take Nova off this computer".

## Build it yourself

You need Git, [rustup](https://rustup.rs), and Xcode's command line tools or the Visual Studio C++ build tools. The right Rust comes by itself.

```sh
git clone https://github.com/naidx0/nova && cd nova/window
cargo run --release --locked
```

To look at it with a pretended agent and an empty folder of its own:

```sh
cargo run --locked --features harness -- --data /tmp/nova-try --pretend
```

- `window/` draws the window. `DESIGN.md` says how it should look and move.
- `crates/nova-host` runs the agents in a process of its own, `crates/nova-agents` speaks to each of them.
- `crates/nova-server` is Nova without a window. `python3 tools/server.py` tries all of it in containers.
- `crates/nova-desk` is what the window shows, without a pixel. Most tests are there: `cargo test -p nova-desk`.

## Licence

[MIT](LICENSE). Nova stands on work of others, above all on StencilKit from [Tern](https://github.com/stencil-hq/tern). [THIRD-PARTY.md](THIRD-PARTY.md) names all of it. The names and marks of the agents belong to their makers.
