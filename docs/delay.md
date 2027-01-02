# From a write to the other desk

Run from the native workspace with no public addresses. On the shared Windows builder use
the queue and target directory below. Remove the clock override for real elapsed time.

~~~powershell
$env:CARGO_TARGET_DIR = "C:/dev/astra/target"
$env:NOVA_VIRTUAL = "1"
python C:/dev/swarm/turn.py cargo test --offline --locked -p nova-road --test simulated -- --ignored --exact company::delay::measure --nocapture
~~~

Two engines, two private folders, memory key stores, a pretend agent and a window through
the second engine's local control pipe. A transport below QUIC delays every packet by half
the round trip and drops 1% with seed 71. Count both directions including ACKs and retries.
The clock starts after a successful write, before fanout. A press runs the other way, from
send through the first working write. The last checkpoint is the desk, before painting.
Subtract one crossing only. A separate word takes an extra 50 ms below encryption.
Each state has 24 samples. Each stream lasts a minute. A cut loses packets in flight.
A restart loses even the close, keeps the database and restores the same test identity.

## Predictions before changing delivery

Line numbers below are for d7e774797. Paths start under native/crates and omit the
nova- prefix and src/. Costs are predictions for a small message on an otherwise
idle 60 ms round trip. Zero means no timer or extra crossing. A lock can still
wait for its holder. Where the workload matters more than the clock, the table
gives the amount of work instead. The walk cannot separate every CPU cost.

### While the line works

| Location | Work and expected share |
| --- | --- |
| host/pretend.rs 1339, host/turn.rs 1996, 2247, 2401, 2527 | The pretend agent waits 15 to 190 ms between fragments. This precedes the measurement. The worker selects a channel receive, no poll interval. A 256 KiB split bounds a single piece. |
| host/turn.rs 2255, 2269, model/times.rs 27 | On the first response the selected agent can need a write. Every 15 seconds of wall time the next event may also write a heartbeat row. Neither waits for a heartbeat. These writes precede the word and can queue frames ahead of it. |
| host/lib.rs 902, 927, 949, store/lib.rs 334, 343, 533, store/pieces.rs 34 | The host core mutex covers storage and fanout. A first fragment writes an item in a SQLite transaction. Later fragments each encode one recovery tuple, seek and write it, then append to the in-memory string. No per-word sync. The word clock starts here, after the append. |
| host/lib.rs 651, store/lib.rs 554, store/pieces.rs 47 | The first append wakes a one second checkpoint. Under the same mutex it writes the complete growing items to SQLite and overwrites the log. Zero scheduled delay for delivery, but a concurrent write can block on disk here. |
| host/tools.rs 2696, 2775, host/lib.rs 1671, 1709, 1723, 661 | State clock starts after the transaction. Notifications, copies and plan checks precede fanout. Items go first. A working helper without a question can wait 0 to 250 ms behind any row, even on its first appearance. A quick end can replace that first state entirely. Questions and ends flush the queue. Ordinary states should cost under 10 ms in total. |
| store/rooms.rs 52, host/lib.rs 955, 1733, host/guest.rs 190, 311 | One map lookup, a text copy and scans of the windows. The host encodes one owner frame even if all recipients are guests. Each guest gets a separate encoding after its visibility check. No extra encoding per owner window. |
| link/frame.rs 31, 44, 127, 146, 156, 168 | JSON again, this time for the wire, with two full ids, offset and four length bytes. One allocation copied to shared bytes. Each line locks to enqueue and check backlog, the writer locks to pop and may check for shutdown. Notify wakes a sleeping writer. No batch delay. A blocked write holds the FIFO. Above 8 MiB of news that window reconnects. Replies over 8 MiB stop further input until there is room. The two second deadline only applies on shutdown. |
| road/native.rs 566, 598, road/access.rs 105, road/dial.rs 72, host/guest.rs 55 | Each read and write checks an atomic grant. Guests have another atomic gate. New bytes on the reader update a timestamp under a mutex. No key store or peer book lock on a normal packet. |
| road/dial.rs 46, 362, road/tests/simulated/net.rs 292 | One 30 ms crossing plus timer resolution, encryption and link scheduling. A single ordered stream can wait for a lost packet or a large earlier frame. The 64 KiB send window limits outstanding data. ACKs are requested immediately, with no need to wait for one per word. Loss costs a repair, potentially several RTTs. |
| road/control.rs 371, 413, 428, link/local.rs 143 | Engine B copies raw bytes both ways through its local pipe. No JSON translation or batching. Split halves share access to each stream. On Windows the 10 ms busy-pipe retry applies only at open. The two second drain is only for a clean end or refusal, not a read error. |
| link/frame.rs 80, link/client.rs 114, 262, 280, 384, 593 | Read enough for a complete frame, no wait to fill the 16 KiB reserve. One JSON decode and one slot in a 256-message channel. A stalled reader blocks further processing. Grow never advances the replay revision. Expect under 10 ms total extra for an ordinary word, including pipe, desk and simulated timer error. |
| desk/lib.rs 849, 906, 977, 3369, desk/chat.rs 473, 627, desk/same.rs 64, road/tests/simulated/window.rs 129, 175 | Direct append and row invalidation. Only a gap reopens the thread, adding one RTT. Take drains changes and may rebuild a stale list. Memory copying is gated by a dirty flag. No timer to the desk. The walk includes this drain and excludes drawing. |
| desk/acts.rs 414, link/client.rs 212, 248, 378, host/lib.rs 837, 1042, 1117, host/health.rs 621, host/acts.rs 35 | A press goes through the opposite FIFO and one crossing. The host takes its core lock for device activity, at most one timestamp write per minute, then for the window and act. Even a message with no files dispatches a blocking file check. Expect a small scheduling cost normally, the entire blocking pool backlog under load. Durable commit and worker startup are included up to the working write. |

### If the line stops

| Location | Work and expected share |
| --- | --- |
| road/dial.rs 79, 133, 362, road/access.rs 305 | One watcher per outgoing QUIC connection. Probes every second, every four seconds after 13.5 s quiet, transport keepalive at 4.7 s. First retry after at least 100 ms or twice the RTT, then RTT/3 clamped to 25 to 500 ms. Normally up to 4.5 s from silence to close. Heavy loss raises the floor from 8 RTTs to 20. No datagram probes on old peers without support. |
| road/native.rs 207, 627, 670 | With relays configured a write wakes a second check after two seconds for large packets stuck on a direct route. Failed addresses go behind a mutex for 20 s. Zero on the simulated path, which has no relay. |
| road/native.rs 213, 254, 284, 313, 429 | The startup wake is sent only with relays configured, only to owner windows. Only a pending dial listens. Predict that a silent open stream will miss a restart and wait several seconds. While the relay is absent the host searches every 1, 5 or 30 seconds. |
| link/client.rs 25, 161, 314, 348, road/dial.rs 29 | A working connection normally retries in 10 ms. Failures double up to two seconds. The two second absence grace hides a brief break without delaying dialing. A foreground press can interrupt a retry or add one dial per second. The dial deadline is ten seconds, the road greeting deadline 30 seconds. |
| road/control.rs 90, 363, road/native.rs 495, 591, road/access.rs 195, 305 | One local postcard request and reply. The first stream mutex and peer book protect reuse, then a fresh grant check. A working connection can be kept for five seconds, saving a handshake. Dropping a failed connection should never wait five seconds. |
| road/dial.rs 169, 348, 377, 390, road/native.rs 390 | A cold handshake costs one RTT. Waiting for confirmation in a 5 ms poll costs another RTT before OPEN. The spare starts after three seconds. Avoid a confirmation wait only where a relay cannot take the handshake away. |
| road/dial.rs 255, 294, 324, road/native.rs 239 | A relay retry uses the name and recent-break mutexes. Probes run in parallel with ordinary dialing. Connect deadline 1.5 s, silent socket check 50 ms, collection up to 200 ms after first success, new route primer up to 50 ms. No contribution to the private transport. |
| host/lib.rs 762, 778, 873, 963, link/client.rs 363, 621, desk/lib.rs 1077 | Hello to Welcome costs one RTT. Acts replay in order, open threads before list, then the fence. This costs another RTT plus transfer and processing. Rows split above 200 and thread snapshots around 128 KiB. A cold list should take about 240 ms before loss, a warm one about 120 ms. |

## What moved

The readings below are from a Windows test build. Neither an installed app nor a
public relay was involved. The line limits each sender to 1 Gbit/s. Even on the
virtual clock QUIC has pacing and loss recovery. The simulated crossing uses a
Tokio timer, which can run late. The tables leave that delay in the result and
show it separately. Desk time runs from a decoded fragment in the window through
applying it and draining the outbox. It is already included in word time.

The two binaries came from ddff7107ab and ceb549bf11, using the same locked
dependencies and test profile. For each commit run the command above with
`--no-run` in place of `-- --ignored` and everything after it. Save the reported
simulated test executable under a separate name. Run each executable with
`--ignored --exact company::delay::measure --nocapture`, alternating before and
after five times. Keep the same clock setting for both. Use `NOVA_MESSAGES=1` on
the new build to print the sizes by kind of the first and last turns. Those sizes
are JSON after decoding. The byte totals in the tables come from the transport.

Each entry gives the middle of five readings, then the smallest and largest if
they differ. Times are milliseconds after subtracting one crossing for presses,
words, helper and state changes. Cut and restart are elapsed from restoration and
from starting the new engine. Messages count frames delivered to the distant desk
during the stream. Bytes and datagrams count both ways, including loss and retries.
The load after each table is average CPU use over the run from GetSystemTimes and
the highest process counts sampled at the start and every eight seconds. Counts
cover Cargo, compilers, linkers, nextest and Node. They cannot identify all
activity. Wall time changes the number of fragments the pretend agent can make
in one minute. Compare equal fragment counts on the virtual clock.

### Checks that isolated a cause

| Change | Before | After |
| --- | --- | --- |
| cf4eb116d4, notify the reader when the paired owner calls | Restart without a close waited 4298 ms on a clean 60 ms line. A normal restart announcement reached pending dials only, and a direct host with no relay never sent it. | In the first lossy walk the restart changed from 4360 to 509 ms. An announcement prompts a check of the old path. |
| b3de20e677, hold only further progress | A helper first appeared after 281 ms including transit. | The clean test requires less than 55 ms including transit. The early change alone measured 55 ms. Sending fewer thread rows was also needed. |
| 352bf44269, return when there is no path | Text and named references both waited for the occupied file worker. | Both finish with the worker still occupied. An absent local file still fails. |
| 45da25e855, fold the speaker and working mark into the write | The first list frame after a press included two superseded versions. | Just the committed row. In the next walk working fell from 17/25 to 6/12 ms at 60 ms RTT. |
| 3a61c895e0, open once the direct peer is authenticated | The extra handshake confirmation and polling took the list to 251 ms. | 191 ms for a known host. Pairing and a relay still wait for confirmation. |
| 57b52b3ca9, stagger the spare handshake | A cut 500 ms after opening left a 2084 ms wait for the next retry. | With cuts at 0, 250, 500 and 750 ms the waits were 523, 273, 673 and 423 ms. |
| a70bebd92e, shorten repeated times | 545914 bytes for 24 turns without loss. Questions took 41/63 ms. | 354678 bytes and 37/49 ms. |
| ceb549bf11, combine agent choice and the next working line | The last turn still had a two-row frame, 7345 bytes decoded. | 257288 bytes over 24 clean turns, questions 19/19 ms and done 14/19 ms. |

These are individual diagnostic runs on the virtual clock. The complete comparisons
below include loss. The 24 turns follow one another immediately. A few generated
packets lost earlier in that burst can still delay a later frame on the ordered
stream. Changing the byte count changes which packets meet the seeded drops.

### Compatibility

A new reader adds `short_times: true` inside Hello. An earlier host ignores that
field. An absent field means false. The host only uses the new shape for a single
live thread row for an owner device that opted in. The guest filter always gets
the complete original model. Snapshots, local windows and older readers still use
the previous shape. One short frame holds its own revision, thread, the pairs of
time differences and a bit for each wait. Starting at the thread's touched time,
add the first difference to get a start and the optional second one to get an end.
Continue from the end or, when absent, the start. Addition wraps at 64 bits so
even a clock moving backwards is reversible. There is no state shared between
frames. Pairing, grants, encrypted transport and the protocol version are unchanged.

### Limits

At 60 ms the word met 10/25 ms. About 16.4 ms of the simulated packet timer's
p95 came from waking late, while applying a decoded fragment cost about 0.2 ms
at p95. Percentiles cannot be subtracted to assign the rest. A current-thread
runtime drives a pair, so disk work can also hold up a packet. These runs include
CPU contention. They cannot predict an installed Mac and PC.

Working and needs-you were faster on the wall clock. Neither reliably met 10/25.
Done took longer in the middle run, and the press tail grew. On virtual time the
burst still left the question and completion behind earlier traffic. The planted
50 ms was always visible, plus the delay of the turn carrying the control word.
Restarts at 150 ms and some cuts at 20 ms still exceeded one second. Idle CPU
was not measured. No new periodic task runs on a healthy line.

The measurements precede the helper and relay fixes below. The walk opens its
main thread before any helper starts. It has no public or local relay. It does
not measure these last two paths.

## Wall clock

### 20 ms round trip

| What | Before | After | Before p95 | After p95 |
| --- | ---: | ---: | ---: | ---: |
| Word | 6.2 (6.1 to 6.5) | 6.2 (6.2 to 6.4) | 7.1 (7 to 7.2) | 7.3 (7.1 to 7.3) |
| Working | 35.1 (30.6 to 40.8) | 19.9 (19.5 to 20.3) | 52.4 (39.5 to 76) | 24.6 (21 to 70) |
| Needs you | 15.1 (14.1 to 17.1) | 15.9 (7.6 to 17.4) | 30 (18.5 to 44) | 25.8 (19.5 to 29.3) |
| Done | 12.2 (9.9 to 13.7) | 15.8 (6.1 to 22.6) | 21.1 (20 to 24.8) | 28.9 (15 to 30.9) |
| Press | 16.8 (9.4 to 21.3) | 16.4 (10.4 to 18.7) | 52.5 (19.8 to 76.9) | 25.1 (18.9 to 107.8) |
| Packet timer | 5.3 (5.1 to 5.3) | 5.2 (5.1 to 5.3) | 5.9 (5.8 to 6) | 5.8 (5.8 to 6) |
| Desk | 0.1 (0.1 to 0.2) | 0.1 (0.1 to 0.2) | 0.2 | 0.2 |
| First helper state | 259.3 (251.9 to 268.5) | 20.9 (13.2 to 41.9) | | |
| Extra 50 ms | 53.8 (51.4 to 130) | 54.1 (52.8 to 69) | | |
| Cut | 445.6 (207.1 to 1944.6) | 363.5 (179.5 to 1521.2) | | |
| Restart | 4408 (4186.2 to 4432.1) | 439.1 (425.8 to 443.1) | | |
| Fragments | 793 (792 to 794) | 793 (789 to 795) | | |
| Messages | 806 (805 to 807) | 806 (802 to 808) | | |
| Bytes | 244237 (243884 to 245311) | 215920 (214851 to 216714) | | |
| Datagrams | 1806 (1799 to 1816) | 1775 (1761 to 1795) | | |
| Dropped | 10 | 13 (11 to 14) | | |

### 60 ms round trip

| What | Before | After | Before p95 | After p95 |
| --- | ---: | ---: | ---: | ---: |
| Word | 2.7 (2.5 to 2.8) | 2.7 (2.6 to 2.8) | 17.9 (17.8 to 18) | 18 (17.8 to 18.1) |
| Working | 45.4 (31 to 49.7) | 15.4 (15.2 to 16.2) | 91.4 (46.4 to 123.7) | 30 (20.6 to 109.8) |
| Needs you | 28.6 (26.1 to 40.1) | 17.4 (13.4 to 28.1) | 73.7 (54.7 to 104) | 42.2 (30.5 to 44.3) |
| Done | 15.3 (13.1 to 17.2) | 18.5 (16.3 to 24.7) | 28.4 (15.8 to 41.8) | 30.9 (28.7 to 39.8) |
| Press | 15.1 (14.9 to 20.3) | 15.3 (14.4 to 15.7) | 21.3 (17.6 to 55.5) | 32.8 (19.6 to 60.4) |
| Packet timer | 1.4 (1.3 to 1.5) | 1.4 (1.3 to 1.5) | 16.4 (16.4 to 16.5) | 16.4 (16.4 to 16.5) |
| Desk | 0.1 | 0.1 | 0.2 | 0.2 |
| First helper state | 258 (254.2 to 269.1) | 15.7 (9.3 to 54.5) | | |
| Extra 50 ms | 64.7 (51.4 to 65.9) | 63.8 (51.6 to 65) | | |
| Cut | 680.8 (411.8 to 2296.8) | 550.2 (361.5 to 687.5) | | |
| Restart | 4200.5 (4186.4 to 4344) | 676.5 (661.1 to 814.6) | | |
| Fragments | 786 (786 to 787) | 787 (783 to 788) | | |
| Messages | 799 (799 to 800) | 800 (796 to 802) | | |
| Bytes | 243114 (241698 to 244687) | 213227 (211258 to 216143) | | |
| Datagrams | 1768 (1767 to 1783) | 1740 (1729 to 1759) | | |
| Dropped | 11 (10 to 11) | 11 (10 to 13) | | |

### 150 ms round trip

| What | Before | After | Before p95 | After p95 |
| --- | ---: | ---: | ---: | ---: |
| Word | 4 (3.5 to 4.3) | 3.9 (3.8 to 4.3) | 16.9 (6.1 to 17.9) | 7.7 (5.8 to 17.7) |
| Working | 77.1 (69.4 to 79.7) | 17.7 (16.7 to 18.4) | 202.7 (93.6 to 232.6) | 34.2 (19.2 to 47.5) |
| Needs you | 127.5 (83.3 to 139.1) | 38.5 (24 to 40.8) | 180.1 (163.5 to 217.8) | 50.5 (34.8 to 55.4) |
| Done | 42.4 (31.6 to 46.7) | 43 (28 to 50.3) | 64.6 (54.1 to 195.8) | 73 (35.8 to 114.8) |
| Press | 17.9 (16.8 to 26.7) | 16.8 (15.3 to 19.6) | 25 (19.9 to 59.3) | 29.9 (19.9 to 38.4) |
| Packet timer | 3 (2.3 to 3.1) | 2.7 (2.6 to 3.1) | 4.6 (4.5 to 15.2) | 4.5 (4.4 to 4.8) |
| Desk | 0.1 (0.1 to 0.2) | 0.1 | 0.2 | 0.2 |
| First helper state | 257.4 (254.1 to 386.7) | 58.5 (39.6 to 73.5) | | |
| Extra 50 ms | 110.9 (98.8 to 300.4) | 80.3 (64.5 to 81.5) | | |
| Cut | 2185.7 (889.4 to 2490.2) | 743 (582.5 to 1034.7) | | |
| Restart | 4135.2 (4020.3 to 4739.4) | 1456 (1209.8 to 2362.5) | | |
| Fragments | 787 (786 to 788) | 788 (783 to 789) | | |
| Messages | 800 (799 to 801) | 801 (796 to 802) | | |
| Bytes | 242007 (241849 to 244015) | 213164 (212324 to 216245) | | |
| Datagrams | 1771 (1767 to 1796) | 1747 (1732 to 1757) | | |
| Dropped | 11 (10 to 11) | 10 (10 to 12) | | |

| Round | Before | After |
| --- | --- | --- |
| 1 | 95.4% cargo 4, cargo-nextest 2, node 4, rust-lld 1, rustc 15 | 82.9% cargo 4, cargo-nextest 2, node 6, rust-lld 2, rustc 12 |
| 2 | 53.2% cargo 6, cargo-nextest 2, node 4, rust-lld 1, rustc 7 | 79.5% cargo 6, cargo-nextest 2, node 4, rust-lld 1, rustc 10 |
| 3 | 96.1% cargo 3, cargo-nextest 2, node 6, rustc 8 | 67.4% cargo 3, cargo-nextest 2, node 6, rust-lld 1, rustc 2 |
| 4 | 63.9% cargo 3, cargo-nextest 2, node 4, rust-lld 1, rustc 10 | 84.2% cargo 3, cargo-nextest 2, node 6, rust-lld 4, rustc 10 |
| 5 | 67.9% cargo 3, cargo-nextest 2, node 6, rustc 10 | 89.4% cargo 3, cargo-nextest 2, node 4, rustc 12 |

## Virtual clock

### 20 ms round trip

| What | Before | After | Before p95 | After p95 |
| --- | ---: | ---: | ---: | ---: |
| Word | 1 | 1 | 1 | 1 |
| Working | 1 | 1 | 8 (1 to 8) | 1 |
| Needs you | 9 | 7 (7 to 9) | 23 | 11 (9 to 11) |
| Done | 1 | 7 (1 to 8) | 9 (8 to 9) | 16 (8 to 16) |
| Press | 1 | 1 | 1 | 1 |
| Packet timer | 1 | 1 | 1 | 1 |
| Desk | 0 | 0 | 0 | 0 |
| First helper state | 251 | 7 (7 to 23) | | |
| Extra 50 ms | 57 | 57 (51 to 57) | | |
| Cut | 1672 (1608 to 1698) | 376 (268 to 390) | | |
| Restart | 4384 (4360 to 4384) | 259 (259 to 284) | | |
| Fragments | 856 | 856 | | |
| Messages | 866 | 866 | | |
| Bytes | 250311 (248439 to 250391) | 226416 (225715 to 227034) | | |
| Datagrams | 1918 (1904 to 1923) | 1896 (1884 to 1902) | | |
| Dropped | 15 | 10 | | |

### 60 ms round trip

| What | Before | After | Before p95 | After p95 |
| --- | ---: | ---: | ---: | ---: |
| Word | 1 | 1 | 1 | 1 |
| Working | 17 | 1 | 25 | 12 (9 to 12) |
| Needs you | 43 | 34 (24 to 34) | 87 | 34 (25 to 34) |
| Done | 25 | 34 (25 to 34) | 41 | 34 (25 to 34) |
| Press | 1 | 1 | 1 | 1 |
| Packet timer | 1 | 1 | 1 | 1 |
| Desk | 0 | 0 | 0 | 0 |
| First helper state | 251 | 63 (33 to 63) | | |
| Extra 50 ms | 77 | 75 (68 to 75) | | |
| Cut | 1876 | 381 (265 to 636) | | |
| Restart | 4360 | 449 | | |
| Fragments | 856 | 856 | | |
| Messages | 866 | 866 | | |
| Bytes | 248220 (248214 to 248256) | 228378 (226509 to 228772) | | |
| Datagrams | 1913 | 1907 (1898 to 1915) | | |
| Dropped | 13 | 13 (12 to 14) | | |

### 150 ms round trip

| What | Before | After | Before p95 | After p95 |
| --- | ---: | ---: | ---: | ---: |
| Word | 1 | 1 | 1 | 1 |
| Working | 51 | 1 | 71 | 27 (19 to 27) |
| Needs you | 153 | 79 (55 to 79) | 222 | 79 (55 to 79) |
| Done | 64 | 79 (55 to 79) | 91 | 79 (55 to 79) |
| Press | 1 | 1 | 1 | 1 |
| Packet timer | 1 | 1 | 1 | 1 |
| Desk | 0 | 0 | 0 | 0 |
| First helper state | 251 | 153 (58 to 153) | | |
| Extra 50 ms | 386 | 92 (89 to 95) | | |
| Cut | 819 | 592 (577 to 1031) | | |
| Restart | 4072 | 1024 | | |
| Fragments | 856 | 856 | | |
| Messages | 866 | 866 | | |
| Bytes | 247404 (247388 to 247410) | 227834 (227269 to 228731) | | |
| Datagrams | 1904 | 1889 (1882 to 1890) | | |
| Dropped | 11 | 13 (12 to 13) | | |

| Round | Before | After |
| --- | --- | --- |
| 1 | 95.9% cargo 3, cargo-nextest 1, node 4, rustc 3 | 91.3% cargo 4, cargo-nextest 2, node 4, rustc 2 |
| 2 | 50.2% cargo 4, cargo-nextest 2, node 4, rustc 4 | 49.3% cargo 4, cargo-nextest 2, node 4, rustc 2 |
| 3 | 71.5% cargo 3, cargo-nextest 2, node 6, rustc 7 | 80.8% cargo 3, cargo-nextest 1, link 1, node 5, rustc 6 |
| 4 | 84.1% cargo 3, cargo-nextest 1, node 4, rustc 7 | 74.8% cargo 3, cargo-nextest 1, node 4, rustc 7 |
| 5 | 50.0% cargo 3, cargo-nextest 1, node 4, rust-lld 1, rustc 4 | 43.7% cargo 3, cargo-nextest 1, node 4, rust-lld 1, rustc 3 |

## Follow-up checks on Windows

The shared builder used the queue and target above with `cargo nextest run
--offline --locked --no-fail-fast --status-level pass -p nova-road -p nova-link
-p nova-host -p nova-desk -p nova-model --features nova-road/relay-test`.
The extra relay cases use loopback. On ceb549bf11 it ran 1989 tests, with 1981
passes, 8 failures, 28 skipped and exit 100. The counts by crate were 153/156
road, 49/49 link, 1033/1038 host, 633/633 desk and 113/113 model. Both older
tests and all three version checks passed. The quiet-hour test heard no
application messages and counted less than 67000 bytes.

Running those eight failures on the original 4febb3bcb sources in a private
folder reproduced six, exit 100. Three were relay cases.

* A relay can disappear between opening the door and starting its watcher.
  Previously the watcher waited for an initial connection before it ever
  looked. The test that loses the line twice first waited 9.06 s. The test
  where the usual line returns on a probe timed out. 7cc7fbb460 starts
  looking when the first status is already offline. Both tests then passed.
* If the usual relay takes over during a greeting, the first connection can
  also steal that greeting. The original took 9.22 s for an owner and the
  first change alone timed out. 013c25fc49 takes the initial sample before
  spawning and releases pending greetings even on the first return. All
  three ordered tests now pass their existing two-second owner limits.
* Opening a helper could show a running command below the old heading.
  f7b1c48381 flushes pending progress on open. That alone still failed at
  helpers.rs line 67 when the command began after opening. 825d3bff41 sends
  that active helper's working heading before the command. Completion still
  follows the words. The existing ten-helper batching test also passed.

One rerun hit an older host artifact in the shared target and failed to build
with exit 101. Using `--config profile.dev.package.nova-host.debug=1` and the
same option for nova-link and nova-road gave separate builds. On 013c25fc49
all 13 focused tests passed, exit 0. These were the six new road cases, the
three ordered relay cases, the ordinary relay return, the helper heading,
the ten-helper batch and the server update. The latter had once used an
unpinned fake package on its third call but passed on the original and on
both retests. The full set was not rerun after the follow-ups.

Three unrelated host failures also failed on the original and on the first
retest. The shell did not keep the engine open (leave.rs 219), the shared
terminal timed out (house/mod.rs 52), and a Windows command reported Theirs
instead of Over (terminal.rs 429). No terminal code changed. A queued
message still gets a second item write to set its position. The two writes
share one item in the outgoing frame. Existing warnings include function
pointer equality in model/plugs.rs and unused bindings or imports in
desk names, taste and sees, host desk, always and tools, and road inbox.

## When the direct way lets only small packets through

A VPN or a new network can do that, in one direction or in both. The small packets
of a line go on there, so it looks alive, and what carries words is lost. This is how
the line goes over the relay and stays there, added for 0.0.15 (#750). It takes the
place of the 20 s in the table above.

* Who writes looks every two seconds whether at least three packets were lost, and
  half of all that was sent, while nothing came back. Far apart too few packets go in
  that time, so such looks count together. Then the line is closed and opened anew.
  Packets with which the kit only tries a larger size do not count: a VPN that takes
  1,280 bytes loses those, and every word arrives.
* Who lost an answer on a direct way sets that way aside. Later calls on it are left
  to the relay, or to another direct way. Who still calls there after two seconds has
  nothing else and is let in. Where this computer has lost its own usual line to the
  relay it is one second. Others who come meanwhile do not make that time begin anew.
  After a silence of three and a half seconds it is another call.
* Most computers have two direct ways or more. Who missed an answer on one calls again,
  and that call can come first on another one that is as bad. So for five seconds after
  a loss the calls on the other direct ways are left to the relay too, for one second
  each, and a way that a call was left on stays set aside for 20 s at first. This does
  not hold for a way on which a line stands, and not without the relay. Without this
  rule the first call in such a time took 13 s with two ways and 33 s with three, with
  it 3.2 s.
* Such a way counts again when a full packet went there and a full one came back, on
  a line that came in or on one that was opened here. The kit looks at that beside the
  line over the relay, at least once a minute. It is never tried in the place of the
  relay, so nobody waits for it.
* Who answers a call on a direct way and is not greeted within half a second sets that
  way aside for 20 s, then for 40 s, and so on up to five minutes. Whoever called can
  have left in that moment, and that says nothing of the way. Far apart a greeting
  takes longer than that. As soon as it is done the way counts again, and no answer
  got lost.
* As long as a line to a computer stands, also one that it opened itself, the kit
  sends each call only where that line goes. So a call that brought nothing for three
  seconds closes it, if it goes the direct way and this computer has its relay, or as
  soon as it has it back. The other computer may also just be busy, so for each of them
  that happens at most once in five minutes.

Measured on Linux on 2 January 2027, before on 3fda99319. The first five rows are the
tests in `road/tests/simulated/gap.rs`, the last two used real sockets, and in the
first of these a rule of the firewall dropped all over 500 bytes for 150 s.

| | Before | After |
| --- | --- | --- |
| Ten minutes of the played clock, eight at once, nothing large toward the window | 48 of 145 rounds red | 0 of 145, and 0 of 145 toward the engine and toward both |
| A computer wakes in that time | never found, 62 of 62 | found after 4.0 s, 0 of 32 red |
| A window opens there while the other computer uses this one | never, 48 of 48 | 3.5 s, 0 of 48 red |
| Two that use each other, both windows open | never, 24 of 24 | 7.3 s, 0 of 24 red |
| What is said arrives, with 250 ms from one to the other | after 39 to 85 s or never | 8.4 to 8.9 s, 0 of 72 red |
| Two that use each other, the window closed and opened three times | away for 121 to 123 s, no answer | away for 1.9 to 2.0 s, the answer after 7.2 s |
| A computer wakes and nothing is in the way, one uses the other, or each the other | 68 and 86 ms | 68 and 87 ms |

After those 150 s the line goes the direct way again within a minute, 29 s here, and
is there over the relay until then. A real VPN and two real computers were not tried.

Often only one of two direct ways is bad. Here a window opens, its call is heard first
on the bad one, and another window opens a few seconds after that one has closed. Also
from `gap.rs`, in 0.0.15 (ce420f0d1) and now:

| | 0.0.15 | Now |
| --- | --- | --- |
| Both have the relay | 3.1 s, and 3.1 s the next time | 3.1 s, then 0.1 s |
| Who is called has lost the relay | 3.1 s and 3.1 s | 3.1 s, then 0.1 s |
| Who calls has no relay | 3.1 s and 3.1 s | 4.1 s, then 0.1 s |
| The relay is back after 40 s, its usual line is not yet | 3.1 s and 3.1 s | 3.1 s, then 0.1 s |
| The same with one direct way, and that one is bad | 3.2 s, then 0.2 s | 3.2 s, then 0.2 s |
| Nothing is bad, with 300 ms from one to the other | 1.9 s | 1.9 s |
| The relay comes back while a window waits for its line | there 5.0 to 9.0 s later | 0.5 to 1.2 s later |
