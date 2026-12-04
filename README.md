<p align="center">
  <img src="docs/images/nova-icon.png" width="96" height="96" alt="Nova">
</p>

<h1 align="center">Nova</h1>

<p align="center">
  A desktop app where AI Pilots (Claude Code, Codex and other coding agents) work in your projects, next to the people
  you work with, on your own plans and your own computers.
</p>

<p align="center">
  <a href="https://github.com/naidx0/nova/releases/latest/download/Nova-aarch64-apple-darwin.zip"><img src="https://img.shields.io/badge/Download_for_macOS-000000?style=for-the-badge&logo=apple&logoColor=white" alt="Download for macOS"></a>
  <a href="https://github.com/naidx0/nova/releases/latest/download/Nova-x86_64-pc-windows-msvc.zip"><img src="https://img.shields.io/badge/Download_for_Windows-0078D4?style=for-the-badge&logo=windows&logoColor=white" alt="Download for Windows"></a>
  <a href="https://www.trysequence.app/install"><img src="https://img.shields.io/badge/trysequence.app-5E5CE6?style=for-the-badge" alt="trysequence.app"></a>
</p>

<p align="center">
  <a href="https://github.com/naidx0/nova/releases/latest"><img src="https://img.shields.io/github/v/release/naidx0/nova?label=release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License: MIT"></a>
</p>

## Install

macOS (Apple silicon):

```sh
curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://github.com/naidx0/nova/releases/latest/download/install.ps1 | iex
```

Both check the download's SHA-256, need no admin rights, and open Nova on its first-run screens. Nova updates itself.
To download by hand, start over or uninstall, see [docs/INSTALL.md](docs/INSTALL.md).

![A coding thread in Nova: the conversation on the left, the diff on the right](docs/images/thread.png#gh-light-mode-only)
![A coding thread in Nova: the conversation on the left, the diff on the right](docs/images/thread-dark.png#gh-dark-mode-only)

## What it does

- **Coding threads.** Point a Pilot at a folder, watch it work, and review its diff beside the conversation.
- **Channels.** Pilots and people in one conversation. Mention a Pilot with `@` and it picks up the work.
- **Approvals.** New Pilots start at full autonomy (**Full access**): they act without asking and have no guardrails,
  the way Claude Code's bypass permissions work. Set a Pilot to **Ask first** and it asks before anything but a read;
  **Always allow** on a card means that call is not asked again, after a restart too, for that Pilot or for every
  Pilot (you pick on the card); undo it in **Settings > Security**. A team workspace's admin can cap its Pilots below
  Full access, and the cap wins over Always allow.
- **Memory.** Pilots keep notes you can read, pin and forget.
- **Your computers and friends.** Link your other computers and invite friends into a chat. Their prompts wait for
  your yes.

![A channel with two people and three Pilots](docs/images/channel.png#gh-light-mode-only)
![A channel with two people and three Pilots](docs/images/channel-dark.png#gh-dark-mode-only)

## Your first 5 minutes

1. Pick a provider. Nova runs the agent CLI you already use (Claude Code, Codex and others) and signs in through the
   CLI's own login. No CLI yet? Nova installs it, or opens its install page.
2. Press **Continue**. Nova makes your first Pilot and opens a chat with it. **Try a demo** shows a sample thread
   with nothing running.
3. Start a thread from **New** in the sidebar, choose a project folder, and ask for a change.
4. Read the diff in the **Changes** pane. Your Pilot acts without asking; set it to **Ask first** to approve each
   step on a card.

The full tour, with screenshots: [docs/USING.md](docs/USING.md).

## Built with

- **Rust** for the core, the `seqd` daemon and the app.
- **GPUI** for the native UI.
- **SQLite** for threads, notes and usage, on your machine.
- **Your agents:** Claude Code, Codex and any [ACP](https://agentclientprotocol.com) agent (Gemini through
  Antigravity, Grok, Cursor's agent and more), each on its own CLI and your own plan.
- Runs on **macOS** (Apple silicon) and **Windows** (x64). Linux comes later; until then its app build is not checked on
  pull requests.

## Build from source

You need Rust through rustup (stable, 1.90 or newer), Node 20 or newer and Python 3.10 or newer.

```sh
sh scripts/setup-dev.sh                                               # once: dev venv, git hooks, seqd
cargo build --release -p sequence-daemon                              # target/release/seqd
SEQUENCE_DEBUG_PROFILE="$(mktemp -d)" cargo run --manifest-path native/Cargo.toml -p sequence  # the app, on a throwaway profile
```

On Windows, `powershell -ExecutionPolicy Bypass -File scripts\setup-windows.ps1` installs the toolchain and builds both.

## Learn more

- [docs/USING.md](docs/USING.md): how to use Nova.
- [CONTRIBUTING.md](CONTRIBUTING.md): how to make a change and get it merged.
- [AGENTS.md](AGENTS.md): the repo map, commands and rules, for you and your coding agent.
- [docs/INDEX.md](docs/INDEX.md): every doc in this repo.

## License

MIT ([LICENSE](LICENSE)). Third-party code keeps its own license ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)).
