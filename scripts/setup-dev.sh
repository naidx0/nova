#!/bin/sh
# Run: sh scripts/setup-dev.sh   (macOS and Linux; Windows uses scripts/setup-windows.ps1)
# Gets a fresh checkout to a green tier 1 of the touched gate: a project-local venv .venv-dev (it ignores itself) with exactly the two
# packages the script tests import (PyYAML for ci-workflow, Pillow for make-icon.py --check), and one built seqd for bench-agents.
# The gate puts .venv-dev/bin first on PATH by itself; for a bare `node --test`, `. .venv-dev/bin/activate` first.
# Safe to run again: an existing venv is kept, the pins are re-applied, cargo rebuilds only what changed.
set -eu
cd "$(dirname "$0")/.."

# Native arch and >= 3.10: an x86_64 python under Rosetta on Apple silicon (or an old system one) loads native wheels badly.
# One name per arch: Windows' Python says AMD64 where Git Bash's uname says x86_64, macOS says arm64 where Linux says aarch64.
arch=$(uname -m | tr '[:upper:]' '[:lower:]' | sed 's/^amd64$/x86_64/; s/^arm64$/aarch64/')
py=""
for c in python3.14 python3.13 python3.12 python3.11 python3.10 python3 python /opt/homebrew/bin/python3; do
  command -v "$c" >/dev/null 2>&1 || continue
  if "$c" -c "import platform, sys; m = {'amd64': 'x86_64', 'arm64': 'aarch64'}.get(platform.machine().lower(), platform.machine().lower()); sys.exit(0 if sys.version_info >= (3, 10) and m == '$arch' else 1)" 2>/dev/null; then
    py=$(command -v "$c"); break
  fi
done
if [ -z "$py" ]; then
  echo "setup-dev: no python3 >= 3.10 for $arch on PATH (macOS: brew install python; Linux: your package manager's python3 and python3-venv)" >&2
  exit 1
fi
echo "setup-dev: python $py ($("$py" -c 'import sys; print(sys.version.split()[0])'))"

# One venv per machine, linked into each worktree: a new worktree needs no download (nothing online).
# pip runs only when the pins are missing, so only the first setup on a machine reaches PyPI.
# A venv's python: bin/python3, or Scripts/python.exe on Windows (Git Bash).
vpy() { if [ -x "$1/Scripts/python.exe" ]; then echo "$1/Scripts/python.exe"; else echo "$1/bin/python3"; fi; }
shared="${SEQ_DEV_VENV:-${XDG_CACHE_HOME:-$HOME/.cache}/sequence-dev-venv}"
[ -x "$(vpy "$shared")" ] || "$py" -m venv "$shared"
"$(vpy "$shared")" -c "import yaml, PIL, sys; sys.exit(0 if (yaml.__version__, PIL.__version__) == ('6.0.3', '13.0.0') else 1)" 2>/dev/null \
  || "$(vpy "$shared")" -m pip install --quiet --disable-pip-version-check pyyaml==6.0.3 pillow==13.0.0
[ -e .venv-dev ] || ln -s "$shared" .venv-dev
"$(vpy .venv-dev)" -c "import yaml, PIL; print('setup-dev: .venv-dev has PyYAML', yaml.__version__, 'and Pillow', PIL.__version__)"

# The fidelity harness's venv (tools/fidelity/requirements.txt), shared the same way; reinstalled only when the file changes.
fid="${SEQ_FIDELITY_VENV:-${XDG_CACHE_HOME:-$HOME/.cache}/sequence-fidelity-venv}"
[ -x "$(vpy "$fid")" ] || "$py" -m venv "$fid"
want=$(cksum < tools/fidelity/requirements.txt)
[ "$(cat "$fid/.requirements" 2>/dev/null)" = "$want" ] || { "$(vpy "$fid")" -m pip install --quiet --disable-pip-version-check -r tools/fidelity/requirements.txt && echo "$want" > "$fid/.requirements"; }
[ -e tools/fidelity/.venv ] || ln -s "$fid" tools/fidelity/.venv

command -v cargo >/dev/null 2>&1 || { echo "setup-dev: no cargo on PATH (install rustup; AGENTS.md: export PATH=\$HOME/.cargo/bin:\$PATH)" >&2; exit 1; }
cargo build -p sequence-daemon
echo "setup-dev: seqd built in ${CARGO_TARGET_DIR:-target}/debug (bench-agents finds it there; keep the same CARGO_TARGET_DIR when you run the tests)"

# Git hooks (hk.pkl): pre-commit checks staged Rust's format; pre-push checks the pushed commits' authorship and that
# they carry no key or real name, in about a second. Once per clone; worktrees share them. Ours replaces hk's pre-push
# hook: it hands the steps every pushed ref (hk passes on only the first) and adds Homebrew to PATH (scripts/hooks/pre-push).
# A clone set up before it must run this again (or copy the file in): the steps refuse a push under an older copy.
if command -v hk >/dev/null 2>&1; then hk install && cp scripts/hooks/pre-push "$(git rev-parse --path-format=absolute --git-common-dir)/hooks/pre-push"; else echo "setup-dev: no hk on PATH (brew install hk): git hooks not installed" >&2; fi
# commit-msg refuses an agent trailer or author when the commit is made (scripts/authorship.mjs msg); needs no hk.
hooks="$(git rev-parse --path-format=absolute --git-common-dir)/hooks"; mkdir -p "$hooks" && cp scripts/hooks/commit-msg "$hooks/commit-msg" && chmod +x "$hooks/commit-msg"
