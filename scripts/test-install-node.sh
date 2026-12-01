#!/bin/sh
# Prove scripts/install-node.sh on real Linux distributions, in Docker, with no published release: build the static
# seq-node for this machine's CPU (Alpine, musl, libdbus compiled in), serve it from a local web server as a release
# would, then in Alpine, Debian, Ubuntu and Fedora install it with one line, run the installed binary until it shows
# a link code (it reaches a public relay and keeps its key in a file, as there is no credential store in a container),
# and check that a bad checksum, an unknown CPU, a missing downloader and a missing terminal are each refused.
# Run from the repository root: sh scripts/test-install-node.sh. Needs Docker; nothing is pushed or published.
set -eu

case "$(docker version -f '{{.Server.Arch}}')" in
  arm64 | aarch64) triple=aarch64-unknown-linux-musl ;;
  amd64 | x86_64) triple=x86_64-unknown-linux-musl ;;
  *) echo "unsupported docker arch"; exit 1 ;;
esac
# Under the repository, not the system temp folder: Docker on a Mac (colima, Docker Desktop) shares the home folder only.
out="$PWD/target/install-node-test"
rm -rf "$out" && mkdir -p "$out"
net=seqnode-install-test
cleanup() { docker rm -f seqnode-www >/dev/null 2>&1 || true; docker network rm "$net" >/dev/null 2>&1 || true; rm -rf "$out"; }
trap cleanup EXIT INT TERM
fails=0
check() { if [ "$1" = "$2" ]; then echo "ok   $3"; else echo "FAIL $3 (want exit $2, got $1)"; fails=$((fails + 1)); fi; }

echo "== build seq-node for $triple"
docker run --rm -v "$PWD:/src:ro" -v seqnode-target:/target -v seqnode-cargo:/usr/local/cargo/registry -v "$out:/out" \
  -e CARGO_TARGET_DIR=/target -e CFLAGS_aarch64_unknown_linux_musl=-mno-outline-atomics -w /src rust:1.100-alpine sh -euc "
    apk add -q musl-dev build-base perl pkgconf linux-headers cmake
    cargo build -q --locked --release --target $triple -p seq-shell --features peers,static-node --bin seq-node
    mkdir -p /out/rel/seq-node-$triple && cp /target/$triple/release/seq-node /out/rel/seq-node-$triple/"
cp scripts/install-node.sh "$out/rel/"
(cd "$out/rel" && tar -czf "seq-node-$triple.tar.gz" "seq-node-$triple" && rm -r "seq-node-$triple" \
  && shasum -a 256 "seq-node-$triple.tar.gz" >"seq-node-$triple.tar.gz.sha256")
mkdir -p "$out/bad" && cp "$out/rel/"* "$out/bad/"
echo "0000000000000000000000000000000000000000000000000000000000000000  x" >"$out/bad/seq-node-$triple.tar.gz.sha256"

docker network create "$net" >/dev/null
docker run -d --name seqnode-www --network "$net" -v "$out:/www:ro" -w /www python:3.12-alpine \
  python -m http.server 8000 >/dev/null
sleep 2
url=http://seqnode-www:8000

# One distribution: get a downloader the way its people would, install with one line, run it until it shows a code.
distro() {
  image="$1"; prep="$2"
  docker run --rm --network "$net" "$image" sh -c "
    $prep >/dev/null 2>&1
    curl -fsSL $url/rel/install-node.sh 2>/dev/null >/tmp/i.sh || wget -qO /tmp/i.sh $url/rel/install-node.sh
    SEQ_NODE_BASE_URL=$url/rel sh /tmp/i.sh --no-start --prefix /opt/bin || exit 10
    /opt/bin/seq-node --version | grep -q '^seq-node ' || exit 11
    mkdir -p /w; /opt/bin/seq-node --work /w --name box --accept-notice >/tmp/run.log 2>&1 &
    i=0; while [ \$i -lt 60 ]; do grep -q 'To link this computer' /tmp/run.log && exit 0; i=\$((i + 1)); sleep 1; done
    cat /tmp/run.log; exit 12"
}
set +e
distro alpine:3.20 ":"; check $? 0 "alpine 3.20 (musl, busybox wget): installs, runs, shows a code"
distro debian:12 "apt-get update && apt-get install -y curl"; check $? 0 "debian 12 (glibc, curl): installs, runs, shows a code"
distro ubuntu:24.04 "apt-get update && apt-get install -y curl"; check $? 0 "ubuntu 24.04: installs, runs, shows a code"
distro fedora:40 ":"; check $? 0 "fedora 40: installs, runs, shows a code"

docker run --rm --network "$net" alpine:3.20 sh -c "
  wget -qO /tmp/i.sh $url/bad/install-node.sh; SEQ_NODE_BASE_URL=$url/bad sh /tmp/i.sh --no-start --prefix /opt/bin
  r=\$?; [ ! -e /opt/bin/seq-node ] && exit \$r; exit 99" >/dev/null 2>&1
check $? 1 "a download that does not match its checksum is refused and nothing is installed"
docker run --rm --network "$net" alpine:3.20 sh -c "
  mkdir /shim; printf '#!/bin/sh\n[ \"\$1\" = -m ] && echo riscv64 || exec /bin/uname \"\$@\"\n' >/shim/uname; chmod +x /shim/uname
  wget -qO /tmp/i.sh $url/rel/install-node.sh; PATH=/shim:\$PATH sh /tmp/i.sh --dry-run 2>&1 | grep -q 'riscv64 CPU is not supported'" 
check $? 0 "an unknown CPU is named and refused"
docker run --rm --network "$net" alpine:3.20 sh -c "
  mkdir /shim; printf '#!/bin/sh\n[ \"\$1\" = -m ] && echo amd64 || exec /bin/uname \"\$@\"\n' >/shim/uname; chmod +x /shim/uname
  wget -qO /tmp/i.sh $url/rel/install-node.sh; PATH=/shim:\$PATH sh /tmp/i.sh --dry-run | grep -q 'x86_64-unknown-linux-musl'"
check $? 0 "an Intel/AMD server picks the x86_64 build"
docker run --rm -v "$out/rel:/r:ro" debian:12 sh -c "sh /r/install-node.sh --dry-run 2>&1 | grep -q 'curl or wget is needed'"
check $? 0 "no curl or wget: says what is needed"
docker run --rm --network "$net" alpine:3.20 sh -c "
  wget -qO /tmp/i.sh $url/rel/install-node.sh; SEQ_NODE_BASE_URL=$url/rel sh /tmp/i.sh --join X --prefix /opt/bin 2>&1 | grep -q 'no terminal'"
check $? 0 "no terminal to type the yes in: refused with a reason"
set -e

[ "$fails" = 0 ] && echo "all install checks passed" || { echo "$fails install checks failed"; exit 1; }
