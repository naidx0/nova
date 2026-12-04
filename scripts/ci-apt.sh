#!/bin/sh
# CI only: installs the Ubuntu packages a job names: sh scripts/ci-apt.sh <package>...
# A package mirror sometimes trickles (one run sat 28 minutes downloading at 38 kB/s). The download runs on its own under a
# 3-minute limit and is tried once more, keeping what it fetched; a good run's 146 MB took 3 minutes at the slowest seen.
# The install then reads only the downloaded files. A second failure of any call fails the step and says which call.
# Only the packages named, no recommends, and no man-page index rebuilt after the install.
set -u
[ "$#" -gt 0 ] || { echo "usage: sh scripts/ci-apt.sh <package>..." >&2; exit 2; }
OPTS="-o Acquire::Retries=3 -o Acquire::http::Timeout=30"

# step <what> <seconds> <apt-get arguments>...
step() {
  what=$1 limit=$2
  shift 2
  for try in 1 2; do
    timeout "$limit" sudo apt-get "$@"
    s=$?
    [ "$s" = 0 ] && return 0
    if [ "$s" = 124 ]; then how="ran past $limit s"; else how="failed (exit $s)"; fi
    echo "apt: $what $how (try $try of 2)" >&2
  done
  if [ "$s" = 124 ]; then
    echo "apt: $what ran past $limit s twice: the package mirror is too slow or down; re-run the job" >&2
  else
    echo "apt: $what failed twice (exit $s); the lines above say why" >&2
  fi
  exit 1
}

sudo rm -f /var/lib/man-db/auto-update
# shellcheck disable=SC2086
step "reading the package lists" 120 update -q $OPTS
# shellcheck disable=SC2086
step "downloading the packages" 180 install -y -q --no-install-recommends --download-only $OPTS "$@"
step "installing the downloaded packages" 300 install -y -q --no-install-recommends --no-download "$@"
