S=${HUNT:-/var/tmp/hunt}/store; cd ${NOVA:-.}
cargo build --release --locked -p nova-store --example hunt 2>&1 | grep -E "^error|warning: unused|Finished" -A8
H=target/release/examples/hunt; mkdir -p $S/s $S/m $S/l
$H fill $S/s/nova.db 100 2500 1000; $H fill $S/m/nova.db 2000 50000 10000; $H fill $S/l/nova.db 20000 500000 100000
cp $S/l/nova.db $S/l/plain.db
for z in s m l; do echo "=== $z"; $H read $S/$z/nova.db; done
python3 $S/plans.py $S/l/nova.db > $S/plans-l.txt
