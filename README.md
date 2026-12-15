<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/design/v2/brand/orbital-aperture-tile-dark.svg">
    <img src="docs/design/v2/brand/orbital-aperture-tile-light.svg" width="96" height="96" alt="Nova">
  </picture>
</p>

<h1 align="center">Nova</h1>

<p align="center">
  A desktop app where AI Pilots (Claude Code, Codex and other coding agents) work in your projects, next to the people
  you work with, on your own plans and your own computers.
</p>

<p align="center">
  <a href="https://github.com/naidx0/nova/releases/latest"><img src="https://img.shields.io/github/v/release/naidx0/nova?label=release" alt="Latest release"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="License: MIT"></a>
</p>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/nova-dark.png">
    <img src="docs/assets/nova-light.png" width="880" alt="A coding thread in Nova: the conversation on the left, its diff on the right">
  </picture>
</p>

## Install

**macOS** (Apple silicon), in Terminal:

```sh
curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install.sh | sh
```

**Windows** (x64), in PowerShell:

```powershell
irm https://github.com/naidx0/nova/releases/latest/download/install.ps1 | iex
```

**A server or another computer, no window** (Linux or macOS), for Nova Connect:

```sh
curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install-node.sh | sh
```

The installers check the download's SHA-256 before anything is unpacked and stop on a mismatch or a missing checksum.
They need no admin rights, put `seqd` (Nova's command line) on your PATH and open Nova on its first-run screens.
`NOVA_VERSION=0.3.0` pins a release and `NOVA_INSTALL_DIR` picks the folder. Nova updates itself after that. To
download by hand, start over or uninstall, see [docs/INSTALL.md](docs/INSTALL.md).

## What it does

- **Coding threads.** Point a Pilot at a folder, watch it work, and review its diff beside the conversation.
- **Channels.** Pilots and people in one conversation. Mention a Pilot with `@` and it picks up the work.
- **Approvals.** New Pilots start at full autonomy (**Full access**), and so does every run of your own: Nova adds no
  permission layer and offers no mode to pick. Each agent runs on its own permissions. A Pilot set to **Read only**
  only reads. What still waits for you is a Pilot's own question, a plan waiting for your go-ahead, and every step of a
  friend's run; a yes covers that one call.
- **Brain.** Pilots keep notes you can read, pin and forget. A note about code is anchored to its file and commit and
  marked stale when the code moves; an idle thread compacts its context before it runs out.
- **Connect.** Link your other computers and run work on them. Jobs on a linked computer survive sleep and reconnects,
  and on macOS a new worktree starts with its build caches already warm.
- **Parallax and Witness.** Parallax runs a check on a working and a broken revision and narrows down what changed;
  Witness finds the cases that tell two readings of an intent apart and replays them.
- **Inline visuals.** A Pilot can answer with a small chart or view, drawn in a sandboxed frame in the chat.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/assets/channel-dark.png">
    <img src="docs/assets/channel-light.png" width="880" alt="A channel with two Pilots, ready to add to the conversation">
  </picture>
</p>

## Checked, and measured

- Nova Connect's device linking is model-checked with TLA+ at 31,608 distinct states, Remote Pilot at 23,806,520, and
  24,531,973 across the six models whose counts are recorded in [docs/formal/README.md](docs/formal/README.md).
- The Rust engine idles at about 6.3 MB on Windows; Electron's Chromium processes are measured separately.
- `seqd` stays under 6 MiB (9 MiB on Windows) and holds no network code; both are hard gates in CI.

## Built with

- **Electron + React** (`desktop/`) for the app, in a sandboxed renderer.
- **Rust** for the engine: `seq-bridge` (the app's authenticated local bridge), `seqd` (the daemon and command line)
  and the crates under `crates/`.
- **SQLite** for threads, notes and usage, on your machine.
- **Your agents:** Claude Code, Codex and any [ACP](https://agentclientprotocol.com) agent, each on its own CLI and your
  own plan.
- Runs on **macOS** (Apple silicon) and **Windows** (x64). Linux has `seq-node` for servers; its desktop build comes
  later.

## Build from source

You need Rust through rustup (stable), Node 20 or newer and Python 3.10 or newer.

```sh
sh scripts/setup-dev.sh                                         # once: dev venv, git hooks
cargo build --release -p seq-bridge -p sequence-daemon          # target/release/seq-bridge and seqd
cargo build --locked -p seq-bridge -p sequence-daemon           # the debug pair the dev app starts
npm ci --prefix desktop && npm run build --prefix desktop       # the app
npm start --prefix desktop                                      # run it (Windows also has Nova-Electron.cmd)
npm run capture --prefix desktop                                # an isolated launch, shot in light and dark
```

On Windows, `powershell -ExecutionPolicy Bypass -File scripts\setup-windows.ps1` installs the toolchain.

## Learn more

- [AGENTS.md](AGENTS.md): the repo map, commands and rules, for you and your coding agent.
- [docs/brand/v2/BRAND.md](docs/brand/v2/BRAND.md): the brand book: type, colour, Pilots, motion and spacing.
- [docs/CORE-API.md](docs/CORE-API.md): the JSON shapes and command and event names the app codes against.
- [docs/CODEMAP.md](docs/CODEMAP.md): one line per crate, module and script.
- [docs/USING.md](docs/USING.md): how to use Nova. [CONTRIBUTING.md](CONTRIBUTING.md): how to get a change merged.

## License

MIT ([LICENSE](LICENSE)). Third-party code keeps its own license ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)).
