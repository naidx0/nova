#!/usr/bin/env bash
# Measures where the time of a job goes. Only on the branch of measurements.
set -uo pipefail
PY=$(command -v python3 || command -v python)
T0=$(date +%s)
t() { local n="$1" s r; shift; s=$(date +%s); "$@"; r=$?; echo "TIME $n: $(( $(date +%s) - s )) s (exit $r, at $(( $(date +%s) - T0 )) s)"; return $r; }

machine() {
  case "$RUNNER_OS" in
    Windows)
      powershell -NoProfile -Command 'Get-CimInstance Win32_Processor | Select-Object Name,NumberOfCores,NumberOfLogicalProcessors,MaxClockSpeed | Format-List; Get-CimInstance Win32_LogicalDisk | Select-Object DeviceID,FileSystem,Size,FreeSpace,VolumeName | Format-Table; Get-PhysicalDisk | Format-Table; try { Get-MpComputerStatus | Select-Object AMServiceEnabled,RealTimeProtectionEnabled,AntivirusEnabled,BehaviorMonitorEnabled,OnAccessProtectionEnabled | Format-List; Get-MpPreference | Select-Object DisableRealtimeMonitoring,ExclusionPath | Format-List } catch { "no Defender: $_" }' ;;
    macOS) sysctl -n machdep.cpu.brand_string hw.ncpu hw.memsize; df -h / ;;
    *) lscpu | grep -E "Model name|^CPU\(s\)|MHz|L3"; free -g; df -h / /mnt 2>/dev/null ;;
  esac
  echo "HOME $HOME; CARGO_HOME ${CARGO_HOME:-}; workspace $GITHUB_WORKSPACE; image ${ImageOS:-} ${ImageVersion:-}"
}

sizes() {
  "$PY" "$GITHUB_WORKSPACE/tools/cloud/sizes.py" "$1"
}

keep() { cp target/cargo-timings/cargo-timing.html "$OUT/$1.html" 2>/dev/null || ls target/cargo-timings; rm -rf target/cargo-timings; }

own() { (cd "$GITHUB_WORKSPACE/crates" && ls -d nova-*); }

first() {
  cd "$GITHUB_WORKSPACE/$AT"
  t fetch cargo fetch --locked
  du -sh ~/.cargo/registry/* ~/.cargo/git/* 2>/dev/null
  t cold cargo nextest run --locked --no-run --timings $WHAT 2>&1 | grep -v Compiling | tail -100
  keep cold
  sizes target | tee "$OUT/sizes.txt"
  # As after a new checkout: every file of ours is newer than what was built.
  local places=("$GITHUB_WORKSPACE/crates" "$GITHUB_WORKSPACE/assets")
  if [ "$AT" = window ]; then
    for it in src tests icons vendor build.rs Cargo.toml; do [ -e "$it" ] && places+=("$GITHUB_WORKSPACE/window/$it"); done
  fi
  find "${places[@]}" -exec touch {} +
  t "all of ours new" cargo nextest run --locked --no-run --timings $WHAT 2>&1 | grep -v Compiling | tail -4
  keep ours-new
  if [ "$AT" = window ]; then
    # The same, without the crates of others that lie in vendor.
    find "$GITHUB_WORKSPACE/crates" "$GITHUB_WORKSPACE/assets" src tests icons build.rs -exec touch {} +
    t "ours new, vendor old" cargo nextest run --locked --no-run --timings 2>&1 | grep -v Compiling | tail -4
    keep vendor-old
    find src tests -exec touch {} +
    t "only the window new" cargo nextest run --locked --no-run --timings 2>&1 | grep -v Compiling | tail -4
    keep window-new
  else
    if [ "$RUNNER_OS" = Linux ]; then
      mkdir -p "$OUT/graph"
      RUSTC_BOOTSTRAP=1 cargo test --no-run --locked $WHAT --unit-graph -Zunstable-options > "$OUT/graph/all.json"
      for p in $(own); do RUSTC_BOOTSTRAP=1 cargo test --no-run --locked -p $p --lib --bins --tests --unit-graph -Zunstable-options > "$OUT/graph/$p.json" 2> "$OUT/graph/$p.err"; done
      ls -la "$OUT/graph"; gzip -9 "$OUT"/graph/*.json
    fi
    for p in nova-desk nova-host nova-model; do
      find "$GITHUB_WORKSPACE/crates/$p" -exec touch {} +
      t "$p new, -p $p" cargo nextest run --locked --no-run --timings -p $p 2>&1 | grep -v "Compiling nova" | tail -40
      keep "p-$p"
      t "$p, then all" cargo nextest run --locked --no-run --timings $WHAT 2>&1 | grep -v Compiling | tail -4
      keep "all-after-$p"
    done
  fi
  # What a store of it would weigh, and how long it takes.
  local tar=tar; [ "$RUNNER_OS" = Windows ] && tar="/c/Program Files/Git/usr/bin/tar.exe"
  zstd --version || true
  t "pack target" bash -c "'$tar' -cf - --exclude=target/cargo-timings target | zstd -T0 -3 -q -o '$RUNNER_TEMP/target.tzst' --force"
  ls -la "$RUNNER_TEMP/target.tzst"
  mkdir -p "$RUNNER_TEMP/un"
  t "unpack target" bash -c "zstd -d -q -c '$RUNNER_TEMP/target.tzst' | '$tar' -xf - -C '$RUNNER_TEMP/un'"
  rm -rf "$RUNNER_TEMP/un" "$RUNNER_TEMP/target.tzst"
}


# Ours as after a new checkout, what lies in vendor as it was.
ours_new() {
  local places=("$GITHUB_WORKSPACE/crates" "$GITHUB_WORKSPACE/assets") it
  if [ "$AT" = window ]; then for it in src tests icons build.rs; do [ -e "$GITHUB_WORKSPACE/window/$it" ] && places+=("$GITHUB_WORKSPACE/window/$it"); done; fi
  find "${places[@]}" -exec touch {} +
}
build() { local n="$1"; shift; t "$n" "$@" 2>&1 | grep -vE "^ +(Compiling|Downloaded|Downloading)|^warning|^ +(\||=|-->|[0-9]+ \|)|^$" | tail -12; keep "$(tr ' ,' '__' <<<"$n")" > /dev/null; }

# Does another place for what cargo fetched unpack faster?
places() {
  rm -rf ~/.cargo/registry/src
  t "unpack crates in home" cargo fetch --locked --offline
  mkdir -p /d/cargo && cp -r ~/.cargo/registry ~/.cargo/git /d/cargo/ && rm -rf /d/cargo/registry/src
  CARGO_HOME='D:\cargo' t "unpack crates on D" cargo fetch --locked --offline
}

# The engine on Windows: the linker, the examples, one package with the features of the whole workspace.
engine2() {
  cd "$GITHUB_WORKSPACE"
  t fetch cargo fetch --locked 2>&1 | tail -1
  places
  build "cold, link.exe" cargo test --locked --no-run --timings $WHAT
  ours_new; build "ours new, link.exe" cargo test --locked --no-run --timings $WHAT
  ours_new; build "ours new, link.exe, no examples" cargo test --locked --no-run --timings $WHAT --lib --bins --tests
  rm -rf target
  export CARGO_TARGET_X86_64_PC_WINDOWS_MSVC_LINKER=rust-lld
  build "cold, lld" cargo test --locked --no-run --timings $WHAT
  ours_new; build "ours new, lld" cargo test --locked --no-run --timings $WHAT
  ours_new; build "ours new, lld, no examples" cargo test --locked --no-run --timings $WHAT --lib --bins --tests
  rm -rf target
  whole
  build "cold, lld, unified" cargo +$NIGHTLY test --locked --no-run --timings $WHAT
  for p in nova-desk nova-host nova-windows nova-pages; do ours_new; build "$p alone, lld, unified" cargo +$NIGHTLY test --locked --no-run --timings -p $p --lib --bins --tests; done
}

NIGHTLY=nightly-2026-12-13
# A cargo that can take the features of the whole workspace for one package, with the compiler that the repository pins.
whole() {
  t "get the other cargo" rustup toolchain install $NIGHTLY --profile minimal --no-self-update 2>&1 | tail -2
  RUSTC="$(rustup which rustc)"; export RUSTC CARGO_UNSTABLE_FEATURE_UNIFICATION=true CARGO_RESOLVER_FEATURE_UNIFICATION=workspace
  echo "compiler: $("$RUSTC" -V); cargo: $(cargo +$NIGHTLY -V)"
}

# Linux: with the features of the whole, has each package alone the same tests as in the whole?
alone2() {
  cd "$GITHUB_WORKSPACE"
  t fetch cargo fetch --locked 2>&1 | tail -1
  cargo nextest list --locked $WHAT --message-format json > "$OUT/whole-as-now.json" 2> "$OUT/whole-as-now.err"; tail -3 "$OUT/whole-as-now.err"
  rm -rf target
  whole
  build "cold, unified" cargo +$NIGHTLY test --locked --no-run --timings $WHAT
  cargo +$NIGHTLY nextest list --locked $WHAT --message-format json > "$OUT/whole-unified.json" 2> "$OUT/whole-unified.err"; tail -3 "$OUT/whole-unified.err"
  for p in $(own); do
    case $p in nova-windows|nova-pages|nova-chrome) continue;; esac
    ours_new; build "$p alone, unified" cargo +$NIGHTLY test --locked --no-run --timings -p $p --lib --bins --tests
    cargo +$NIGHTLY nextest list --locked -p $p --lib --bins --tests --message-format json > "$OUT/alone-$p.json" 2> "$OUT/alone-$p.err" || tail -5 "$OUT/alone-$p.err"
  done
  gzip -9 "$OUT"/*.json
}

# The window: where the time of its one big program goes, and what makes that shorter.
window2() {
  cd "$GITHUB_WORKSPACE/window"
  t fetch cargo fetch --locked 2>&1 | tail -1
  places
  build "cold" cargo test --locked --no-run --timings
  ours_new; build "ours new" cargo test --locked --no-run --timings
  w() { local n="$1"; shift; find src tests -exec touch {} +; build "$n" cargo test --locked --no-run --timings "$@"; }
  w "window new"
  local f='profile.dev.package.nova-window.rustflags'
  find src tests -exec touch {} +
  t "window new, time-passes" cargo test --locked --no-run -Zprofile-rustflags --config "$f=['-Ztime-passes']" > "$OUT/passes.txt" 2>&1; grep -E "^time: +[0-9.]+; .*(total|link|codegen|LLVM|MIR_borrow|type_check|expand|coherence|monomorph|finish_ongoing|pre_lint|parse|resolve|generate_crate_metadata|run_linker)" "$OUT/passes.txt" | tail -40
  w "window new, threads 4" -Zprofile-rustflags --config "$f=['-Zthreads=4']"
  w "window new, threads 8" -Zprofile-rustflags --config "$f=['-Zthreads=8']"
  w "window new, lld" -Zprofile-rustflags --config "$f=['-Clinker=rust-lld']"
  w "window new, lld, threads 4" -Zprofile-rustflags --config "$f=['-Clinker=rust-lld','-Zthreads=4']"
  w "window new again"
}

"$@"
