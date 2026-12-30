S=${HUNT:-/var/tmp/hunt}/store; cd ${NOVA:-.}
cargo build --release --locked -p nova-store --example hunt 2>&1 | grep -E "^error|Finished" -A8
H=target/release/examples/hunt; x="env LD_PRELOAD=$S/slow.so"
for z in s m l; do echo "=== $z catch"; $H catch $S/$z/nova.db; done
for z in m l; do for d in 0 20; do echo "=== $z write, fsync $d"; FSYNC_MS=$d COUNTS=$S/c3 $x timeout 100 $H write $S/$z/nova.db; done; done
for d in 0 20; do echo "=== delete, fsync $d"; cp $S/l/plain.db $S/l/d.db; FSYNC_MS=$d $x timeout 150 $H delete $S/l/d.db; ls -la $S/l/d.db*; rm -f $S/l/d.db*; done
for n in 3000 30000 300000; do echo "=== logs $n"; $H logs $S/logs.db $n; done; rm -f $S/logs.db*
