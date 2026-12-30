#!/bin/sh
# A fresh host, conversation and database for every measurement.
set -eu
cd "$(dirname "$0")/.."
export NOVA_LONG_TALK=100000
for n in 1 2 3; do
  echo "trial $n"
  cargo test --release --locked -p nova-host --features pretend --test all -- big::a_long_talk_keeps_every_message_in_its_inbox_in_order --exact --nocapture
done
