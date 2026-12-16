#!/bin/sh
# CI only: installs the Ubuntu packages a job names: sh scripts/ci-apt.sh <package>...
# A package mirror sometimes trickles (one run sat 28 minutes downloading at 38 kB/s). So the lists and the download are
# each tried twice under a limit, the second download keeping what the first fetched (a good run's 146 MB took 3 minutes at
# the slowest seen), and the install then reads only the downloaded files, once: a stopped dpkg refuses a second go.
# Each call runs as root under `timeout`, which kills it 10 s after the limit if TERM did not. The runner's `timeout`
# (uutils, Ubuntu 26.04) kills only its own child, where GNU's kills the child's group: so apt starts in a process group of
# its own (setsid), and after a try that did not finish that whole group is killed too (its download methods, dpkg), before
# the next try reaches for apt's locks.
# The worst case, 2 x 70 + 2 x 190 + 160 = 680 s, ends inside the step's 12 minutes, so this script has the last word.
# Only the packages named, no recommends, and no man-page index rebuilt after the install.
set -u
[ "$#" -gt 0 ] || { echo "usage: sh scripts/ci-apt.sh <package>..." >&2; exit 2; }
NET="-o Acquire::Retries=3 -o Acquire::http::Timeout=30"

# One try of an apt call: sets `did` to what happened and returns its exit status.
try() {
  limit=$1
  shift
  group=$(mktemp)
  # shellcheck disable=SC2016
  sudo timeout -k 10 "$limit" setsid sh -c 'echo $$ > "$0"; exec apt-get "$@"' "$group" "$@"
  s=$?
  pgid=$(cat "$group")
  rm -f "$group"
  [ "$s" != 0 ] && [ -n "$pgid" ] && sudo kill -KILL -- "-$pgid" 2>/dev/null
  case "$s" in
    0) did="finished" ;;
    124 | 137) did="ran past $limit s" ;;
    *) did="failed (exit $s)" ;;
  esac
  return "$s"
}

# A network phase: two tries, then one sentence with both.
fetch() {
  what=$1 limit=$2
  shift 2
  try "$limit" "$@" && return 0
  first=$did
  echo "apt: $what: try 1 $first; trying once more" >&2
  try "$limit" "$@" && return 0
  echo "apt: $what did not finish: try 1 $first, try 2 $did; the package mirror is slow or down: re-run the job" >&2
  exit 1
}

sudo rm -f /var/lib/man-db/auto-update
# The runner image lists packages.microsoft.com, which sometimes answers 403 and fails the lists although Nova installs
# nothing from it. Every source file naming it goes; Ubuntu's own stay, so a failing Ubuntu mirror still fails the step.
SOURCES=${CI_APT_SOURCES:-/etc/apt/sources.list.d}
for f in "$SOURCES"/*.list "$SOURCES"/*.sources; do
  [ -f "$f" ] && grep -q "packages\.microsoft\.com" "$f" && sudo rm -f "$f"
done
# shellcheck disable=SC2086
fetch "reading the package lists" 60 update -q $NET
# shellcheck disable=SC2086
fetch "downloading the packages" 180 install -y -q --no-install-recommends --download-only $NET "$@"
try 150 install -y -q --no-install-recommends --no-download -o DPkg::Lock::Timeout=60 "$@" && exit 0
echo "apt: installing the downloaded packages did not finish: it $did; it reads no network, so the lines above say why" >&2
exit 1
