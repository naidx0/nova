S=${HUNT:-/var/tmp/hunt}/store; cd ${NOVA:-.}
cargo test --release --locked -p nova-host --features nova-host/pretend --test all --no-run 2>&1 | grep -E "^error|Finished" -A8 | tee /dev/stderr | grep -q "^error" && exit 1
cd crates/nova-host
B=$(ls -t ${NOVA:-.}/target/release/build/nova-host/*/out/all-* | grep -v '\.' | head -1)
go() { rm -rf $S/h; mkdir -p $S/h; cp $S/$1 $S/h/nova.db; rm -f $S/counts; echo "=== base=$1 fsync=$2 ms batch=$3"; HUNT_BATCH=$3 MOST=$4 NOVA_HUNT=$S/h COUNTS=$S/counts FSYNC_MS=$2 LD_PRELOAD=$S/slow.so timeout $((2*$4+60)) $B hunt::inbox --ignored --exact --nocapture 2>&1 | grep -v "^$"; }
for z in s m; do rm -f $S/$z/plain.db; done
go l/plain.db 0 0 240; go l/plain.db 0 200 200
# the store alone after an index on the name: what an index would give
cp $S/l/plain.db $S/l/i.db; python3 -I $S/index.py $S/l/i.db; rm -f $S/l/i.db*
rm -rf $S/h
