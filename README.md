# Nova

Nova is a desktop app where AI Pilots (Claude Code, Codex or any ACP agent) work in your projects next to the people you
work with. It runs on your own subscriptions and your own computers. Pilots ask before they touch what matters, keep a
memory you can read, and hand work to each other in threads and channels.

![A coding thread in Nova: the conversation on the left, the diff on the right](docs/nova-thread.png#gh-light-mode-only)
![A coding thread in Nova: the conversation on the left, the diff on the right](docs/nova-thread-dark.png#gh-dark-mode-only)

Native on macOS (Apple silicon) and Windows (x86_64): a GPUI app over a Rust core. Linux desktop builds come later.

## Install

macOS (Apple silicon):

```sh
curl -fsSL https://github.com/naidx0/nova/releases/latest/download/install.sh | sh
```

Windows (PowerShell):

```powershell
irm https://github.com/naidx0/nova/releases/latest/download/install.ps1 | iex
```

Both check the download's SHA-256 before installing, need no admin rights, and open Nova on its first-run screens.
Nova updates itself from the same releases. To download by hand, start over, or uninstall, see
[docs/INSTALL.md](docs/INSTALL.md). What is in 0.2.0: [docs/release-notes/v0.2.0.md](docs/release-notes/v0.2.0.md).

## Build from source

You need Rust through rustup (stable, tested with 1.99), Node 20 or newer and Python 3.10 or newer. On Linux, the
system packages in `RUN.md`.

```sh
sh scripts/setup-dev.sh                                               # once: dev venv, git hooks, seqd for the script tests
cargo build --release -p sequence-daemon                              # target/release/seqd
cargo build --release --manifest-path native/Cargo.toml -p sequence   # the app
cargo run --manifest-path native/Cargo.toml -p sequence               # dev loop
```

On Windows, `powershell -ExecutionPolicy Bypass -File scripts\setup-windows.ps1` installs the toolchain and builds both.

## Where to go next

- [docs/INSTALL.md](docs/INSTALL.md): every way to install, update and uninstall.
- `CONTRIBUTING.md`: how to make a change and get it merged.
- `AGENTS.md`: the repo map, commands and rules, written for you and your coding agent.
- `docs/INDEX.md`: every doc in this repo, one line each.

## License

MIT ([LICENSE](LICENSE)). Third-party code keeps its own license ([THIRD_PARTY_NOTICES.md](THIRD_PARTY_NOTICES.md)).
