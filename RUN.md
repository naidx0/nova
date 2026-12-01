# RUN.md: build and run Sequence Nova

The short build reference for macOS, Windows and Linux. For a from-scratch Windows setup, run `scripts/setup-windows.ps1`; on macOS/Linux, `sh scripts/setup-dev.sh`.

## Common prerequisites
- Rust via rustup, stable 1.90 or newer (tested with 1.99). Old distro cargo (1.85) is too old.
- Node 20 LTS or newer with npm.
- Rust stable via rustup, Node 20+, Python 3

## Build order (every OS)
```
cargo build --release -p sequence-daemon          # seqd
cargo build --release -p sequence-daemon         # target/release/seqd
cargo build --release --manifest-path native/Cargo.toml -p sequence
```
Dev loop: `cargo run --manifest-path native/Cargo.toml -p sequence`. The scenes (native/scenes) render every screen on fixtures.

## Windows 10/11 (x86_64-pc-windows-msvc)
1. `powershell -ExecutionPolicy Bypass -File scripts\setup-windows.ps1` installs (winget) Rust, Node LTS, VS 2022 Build Tools with the C++ workload, WebView2, then builds seqd and the app.
2. It warns if the repo is under OneDrive (sync locks `target\` and `node_modules\`) and offers to copy it to `C:\dev\sequence-nova`. Accept.
3. Output: `target\release\sequence-next.exe`, `target\release\seqd.exe`, NSIS installer under `target\release\bundle\nsis\`.
4. IPC on Windows is localhost TCP with a port and token file in the app data dir (no Unix sockets). Agent process trees are isolated with `CREATE_NEW_PROCESS_GROUP` and killed with `taskkill /T /F`.
5. CLI detection on Windows counts only `claude.exe`/`claude.cmd` (and the same for codex, gh).

## macOS (aarch64-apple-darwin or x86_64-apple-darwin)
```
xcode-select --install
curl https://sh.rustup.rs -sSf | sh
brew install node
```
Then the build order. The unsigned bundle is `SequenceNova.app` (native/tools/bundle_macos.py, native-macos.yml).

## Linux (x86_64-unknown-linux-gnu, tested on Ubuntu)
```
sudo apt install build-essential libwebkit2gtk-4.1-dev libgtk-3-dev librsvg2-dev libayatana-appindicator3-dev patchelf
```
Then the build order: `cargo build --release --manifest-path native/Cargo.toml -p sequence`.

## Data locations
- App store: OS app data dir (`%APPDATA%\app.sequence.next` / `~/Library/Application Support/...` / `~/.local/share/...`)/sequence.db.
- seqd store: `$SEQUENCE_DB`, else `<data dir>/sequence.db` where data dir is `--data`, `$SEQUENCE_DATA` or `~/.sequence` (USERPROFILE on Windows). Never the current directory; `sequence.db*` is gitignored.
- seqd's accounts.db, usage.db, clis.db live in the same data dir.

## Checks before claiming done
```
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace
cargo test --workspace
# the native e2e live run is covered by the native scenes/tests
node scripts/verify.mjs touched --base origin/main   # the lane gate
```
Windows cross-check from Linux: `cargo check --workspace --all-targets --target x86_64-pc-windows-gnu` (needs mingw-w64).

## Real CLIs
The app finds `claude` and `codex` through your login shell PATH, like a terminal. Sign in with each CLI's own login (`claude`, then `/login`; `codex login`). Sequence never reads token files. Accounts switch only when you click Switch.
