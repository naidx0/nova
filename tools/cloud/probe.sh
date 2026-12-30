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

"$@"
