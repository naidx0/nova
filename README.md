# Nova

One quiet window for all your work with agents: Claude Code, Codex, Antigravity, Grok Build, Devin, OMP and OpenCode, side by side, on the plans you already have. A native app for macOS and Windows, written in Rust. Free and open source.

![Nova with six sessions: an agent changed two files, three helpers check what else could go wrong, and the changes are shown next to the session](docs/nova.png)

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

**A Linux server** or a spare computer, without a window. You control it from Nova on your own computer: [how it works](docs/server.md).

```sh
curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install-server.sh | sh
```

No administrator rights and no account needed. The command downloads one file, verifies its checksum and opens Nova. Updates install automatically. You can turn that off in Settings, General, Computers.

You can also download `Nova.dmg` or `Nova.exe` from the [latest release](https://github.com/naidx0/nova/releases/latest). Nova is not signed by Apple or Microsoft yet, so your computer warns you about a file downloaded in the browser. The command above avoids that.

## The first minute

1. Nova finds the agents on your computer. If one is installed and signed in, you can start right away.
2. If there is none, choose the plan you have. Nova installs that company's own app, and you sign in on that company's own page.
3. Say what you want done. You can choose a folder later.

### Set up another computer

Open **Connections** and choose **Set up**. When you first start Nova, you can also choose **Set up this computer** on a new tab.

- On your first computer, open **Connections** and press **Add a computer**. On the new one choose **I already use Nova on another computer** and enter the link and the six-digit code. Only pair computers you trust.
- Choose **New session on** the paired computer to use its agents and installed plugins there. Keep it online. For a separate connection, choose **Sign in here too** on a supported service and approve it on this computer.
- **Connections** then shows what works here, what needs the other computer and what needs a sign-in here. Choose **Sign in to all** there, or on the first page after pairing, to go through the missing ones one by one. You can skip one or stop at any time. Your computers share your sessions, your messages, your agents' answers, and the names and results of what runs there. Cookies, keys and sign-ins saved on a computer stay on it, and so do its passwords, unless you send them to another of your computers yourself.
- **From** your other computer: Nova shows how many website passwords are saved there. Click **Import**, then on that computer choose which ones to send and click **Send**. Windows Hello or Touch ID confirms it's you there, if it is set up. They are encrypted on the way, so only the window that asked can open them. A computer that you remove later keeps the passwords it received: if you lost it, change them on their websites.
- **A plugin** shows what a local plugin contains. Choose what to install. Pairing doesn't copy apps or their sign-ins.
- **Chrome**, **Edge** or another browser on this computer: the first click shows how many bookmarks and sites it has, the second imports them. **Import everything** does that for all of them. Cookies and active sign-ins stay in your browser, so sites ask you to sign in again. To use a website where you're already signed in, choose **Open in default browser** from the page menu.
- **Passwords** copies the address of your browser's own export page. Paste it there and download the file. While that row is open, Nova looks for the new file in Downloads and offers to import it. If Nova isn't allowed to look there, click **Choose file**. Anyone who can read the file can read its passwords, so Nova asks to move it to the Trash or Recycle Bin until you do or click **Keep**.
- **On a Mac, sign-ins too.** Turn on **Import sign-ins from other browsers** in Settings (beta). The row is then called **Passwords and sign-ins**, and both are imported directly from the browser you choose. macOS asks you once, and nothing is read before you allow it. You are then signed in to the same sites in Nova, and your agents can use those sign-ins as you allow in Settings. Until you close Nova, **Undo** removes them, but not what you changed or signed in to yourself since then. Some sites, Google first, may still ask you to sign in.

## What is in it

- **Every agent in one place.** Sessions with seven agents, tabs and split view, and helpers that work for a session and report back. Fork a session to try something else from the same point.
- **You decide what they can do.** Ask before commands, Auto, or Bypass: for all of them, or for a single session. In Auto each agent decides what it asks about, so start with the first. What you allowed in an agent's own settings still runs without asking.
- **A browser that you share with them.** You sign in to a site once and stay signed in. An agent asks before it uses that. It can also ask you to sign in with a password you saved, and it never sees that password.
- **A canvas** on which you and an agent draw together.
- **An inbox** for email, messages, tickets and questions from your agents.
- **Routines** that run automatically at the times you set. If you let one read pages with your sign-ins, it can only read. If Nova can't read a link in an email, you only see its address.
- **Other apps on your computer** can start sessions if you allow it: an editor, a script or a shortcut. Turn it on in Settings, General, Sessions, More, where you also see what each one did last. Run the program with `new --help` to see how.
- **Your limits and usage** for each plan, and your other computers and your phone.
- **Keep working when you reach a plan limit.** Switch to another account or another agent in one click, or automatically if you turn that on.

### Comparing models

Open the model picker to compare your signed-in models on the [Artificial Analysis Intelligence Index](https://artificialanalysis.ai/leaderboards/models).
The chart plots index points against benchmark cost in USD per task. That cost is independent of your subscription.
Drag the effort slider to preview your choice. Other models use their last effort or their default. Missing results stay blank.
Nova reads your own snapshot offline from `window/intelligence.csv` in its data folder at startup.
Use a UTF-8 header followed by one row per measurement in the order `row,model,effort,index,usd_per_task`.
Use the model version and the effort name the agent offers. Leave effort blank for models with no effort control.
Without a valid snapshot, Nova keeps using your custom `window/comparison.csv` if present.

## Known limitations

- Nova is not signed. See above.
- Pages use the web engine of your system: WebKit on a Mac, WebView2 on Windows. Passkeys do not work in them yet.
- Intel Macs are not supported, and on Linux there is no window.

## Your data

Nova has no server of its own that sees your work, and it sends no usage data. Your sessions are stored in a folder on your computer. Passwords are stored in Windows Credential Manager, or on a Mac in a file only that Mac can read. Where Windows Hello or Touch ID is set up, it locks your passwords. Once unlocked, they stay open until the computer locks or sleeps, or you quit Nova. Save the recovery code that Nova offers under Websites: it opens them on the same computer after Windows Hello was reset, or when Touch ID no longer does. What you write to an agent goes to the company behind that agent, as it does without Nova. Nova checks GitHub for new versions.

To uninstall Nova, open Settings, General, Computers, More, and choose "Uninstall Nova".

## Build it yourself

You need Git, [rustup](https://rustup.rs), and Xcode's command line tools or the Visual Studio C++ build tools. The right Rust version installs automatically.

```sh
git clone https://github.com/naidx0/nova && cd nova/window
cargo run --release --locked
```

To try it with a simulated agent and an empty data folder:

```sh
cargo run --locked --features harness -- --data /tmp/nova-try --pretend
```

- `window/` draws the window. `DESIGN.md` says how it should look and move.
- `crates/nova-host` runs the agents in a process of its own, `crates/nova-agents` speaks to each of them.
- `crates/nova-server` is Nova without a window. `python3 tools/server.py` tries all of it in containers.
- `crates/nova-desk` is what the window shows, without a pixel. Most tests are there: `cargo test -p nova-desk`.

## Licence

[MIT](LICENSE). Nova builds on the work of others, above all StencilKit from [Tern](https://github.com/stencil-hq/tern). [THIRD-PARTY.md](THIRD-PARTY.md) lists everything. The agents' names and logos belong to their owners.
