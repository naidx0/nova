## History RPC timings

Both debug builds ran the same harness against 5,000 synthetic sessions per provider and 2,000 usage rows. Each column gives median and p95 in milliseconds over 20 calls. The two runs had different background load, so small differences do not establish a speedup.

| RPC | Before `4b3f8ab8` | After `585403e1` |
| --- | ---: | ---: |
| `history.list`, first 200 per provider | 65.16 / 70.76 | 64.90 / 67.28 |
| `history.list`, next 200 per provider | 65.52 / 69.33 | 65.51 / 68.66 |
| `usage` | 1.91 / 4.76 | 1.90 / 4.16 |
| Load averages (1, 5, 15 minutes) | 11.48, 17.88, 16.87 | 10.39, 16.44, 16.40 |

Run the updated harness against each binary with `node crates/seq-bridge/bench/rpc-bench.mjs --bin target/debug/seq-bridge --history 5000 --usage 2000 --threads 1 --warm 1 --iters 20`. Both runs exited 0.
