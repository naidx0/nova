S=${HUNT:-/var/tmp/hunt}/store; cd ${NOVA:-.}/crates/nova-host
B=$(ls -t ${NOVA:-.}/target/release/build/nova-host/*/out/all-* | grep -v '\.' | head -1)
go() { rm -rf $S/h; mkdir -p $S/h; [ -n "$1" ] && cp $S/$1 $S/h/nova.db; rm -f $S/counts; echo "=== base=$1 fsync=$2 ms"; NOVA_HUNT=$S/h COUNTS=$S/counts FSYNC_MS=$2 LD_PRELOAD=$S/slow.so timeout 200 $B hunt::hunt --ignored --exact --nocapture 2>&1 | grep -v "^$"; }
go "" 0; go "" 20; go l/plain.db 0; go l/plain.db 20
rm -rf $S/h
