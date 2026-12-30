# How Nova gets a new version: what could be 10 times faster

Read and measured on `next` 0d3d6ca, with the files of the releases 0.0.7, 0.0.8 and 0.0.9. Nothing of Nova was changed.
All readings: `update/results.txt`, the middle of five with the smallest and the largest, unless it says once.

**Yes, there is a 10x here.** On a fast line for whoever has Windows, from 155 s to 7.4 s with one request and a packed file.
On every line, from 27 to 60 times for Windows, when only what changed is sent. And 309 MB of memory become 8.

## What a person waits, from the press on Check until the new version lies in its place

Windows, Nova.exe 157.9 MB. A pretend line, so read "How it was measured" below.

| line | today | one request | and packed (gz) | only what changed (0.0.8 to 0.0.9) |
|---|---|---|---|---|
| 100 Mbit, 20 ms | **155 s** (once whole; 16.8 s for 16 MB five times) | 15.3 s (10x) | **7.4 s (21x)** | 2.6 s (60x) |
| 10 Mbit, 60 ms | 5.6 min * | 2.6 min * (2x) | 51 s (6.5x, once) | 7.6 s (44x) |
| 1 Mbit, 300 ms, 1 % lost | 39 min * | 33 min * (1.2x) | 13 min * (3x) | 1.4 min * (27x) |

`*` worked out from what a megabyte took in five readings of 3 or 8 MB. All else was measured whole. "Only what changed" is the
time to fetch the patch and the time to use it, each measured alone and added. It counts no other step.

Mac, Nova-mac.zip 50.7 MB, all worked out from the same readings: 100 Mbit 50 s, with one request about 6 s (8 to 9x), with a
patch about 2 s (4.4 MB) or 6 s (29.8 MB). It is a zip already, so packing gives nothing there.

What comes after that, the new version getting its shaders ready, is in no number here: it does not run on Linux.

## Candidates, best first

### 1. One request for all that is missing, and a packed file for Windows. Risk low

- **Cause.** `update.rs:31` and `:217`: a request for each 1 MB. `net.rs:12`: each goes to `latest/download`, which sends it on
  twice, and the client of rune says `Connection: close` always (`rune-http` `message.rs:353`), so nothing is ever used again.
  `update.rs:242`: 0.4 s of rest after each, for one who waits as for one who does not. `pack.py:247`: the exe goes out raw.
- **Numbers.** For one update 456 connections and 456 requests, 304 of them answered by github.com with nothing but another
  address. Of about 1.02 s for each megabyte, 0.08 s is the megabyte. Without the rest alone: 16.8 s to 10.4 s for 16 MB, so the
  rest is only four tenths of it. With one request: 6 connections in all, 3 of them for the list.
- **The claim was** 133 s to 18 s. Here it is 155 s to 7.4 s. The 133 s fit the lead's own probes of the real server (0.40 to
  0.54 s for a piece), mine takes 0.62 s. The end is better than claimed, because one request needs no larger pieces.
- **Packed:** 157,858,816 to 59,387,337 bytes whole (37.6 %, the claim holds). Unpacking takes 0.76 s. xz: 42.6 MB, 1.95 s.
- **The fix.** Ask for `bytes=<have>-` and read on, with no rest when somebody pressed Check, and in the background a rest as
  long as what came before it took. The list names a `.gz` beside the raw file, with a sum of its own; both sums are checked.
- **Mind.** `PATIENCE` (`net.rs:9`) is 60 s for a whole request. Left so, it would cut the one request each minute and Nova
  would then rest an hour. It must become the time in which nothing at all comes.
- **In the background** one request without a rest is worse for others on the line: at 10 Mbit they wait 107 ms behind it and
  36 ms today. Today's 0.4 s is no rest on a slow line: at 1 Mbit others wait 70 ms. With a rest as long as the piece it is
  36 ms, and the fetching takes 1.9 times as long. So the rest that grows is part of the fix and not an extra.

### 2. What is held in memory. Risk low

- **Cause.** `update.rs:190` reads all of the file to count it and holds it to the end of the function. `home.rs:249` reads it
  again and holds it while `ready` (`home.rs:260`, up to 180 s) runs the new program.
- **Numbers.** Peak **309 MB, five times the same**. Read once in small pieces, written and counted together: **8.4 MB (37x)**.
  Time the same: 2.2 s and 2.1 s. The claim of 316 MB holds. On Windows the same lines run; a Mac holds the zip and the program,
  about 170 MB by their sizes.
- **How often.** Each update, on each computer, while the person works. Felt only where memory is short.
- **The fix.** `now.rs:79 taken` does it already for a file that a person opens: use it here, and go on with its sum.
- **Disk.** 316 MB written today for one update (the piece and the copy), 217 MB with gz, about 164 MB with a patch.

### 3. A break costs an hour, and a new release in the middle costs all of it. Risk low

Not in the claims. It is no 10x of speed on a good line, and the largest one on a bad one.

- **Does it go on where it stopped?** Yes, from the same byte. But not soon: any break ends the look (`update.rs:217`, `:232`),
  and the window looks again after 3600 s (`place.rs:23`). Measured: a line cut once at 5 MB of 8 ends today's look at 5.1 s
  with nothing. Asking again after a second: 10.6 s in all, against 8.7 s without a cut.
- **Another version comes out meanwhile.** Each piece asks `latest`, so from then on the bytes are those of the newer file. The
  sum is wrong and all of it is thrown away: the code of all nine versions did so. It counts as refused and begins anew an hour
  later. Nine releases came in 23.4 hours, 2.9 hours apart. By that, about 1 in 70 fetches on a fast line is lost and about 1 in
  5 at 1 Mbit.
- **The fix.** Ask again after 1, 2, 4... seconds, a few minutes long, before it gives up. Fetch the file from
  `releases/download/v<version>/`, the version of the signed list, which also saves one of the two redirects.

### 4. Send only what changed. Risk medium. Worth it, after 1 to 3

- **Numbers.** Made with what `rune-update` has already (feature `delta`, the revision Nova uses, under MIT).

  | | patch | of | made in | used in |
  |---|---|---|---|---|
  | Windows 0.0.8 to 0.0.9 | **5.86 MB** | 157.9 MB raw, 59.4 packed | 56 s | 1.1 s |
  | Windows 0.0.7 to 0.0.8 | 10.67 MB | 157.6 | 73 s | 1.5 s |
  | Windows 0.0.7 to 0.0.9 | 11.19 MB | 157.9 | 76 s | 1.4 s |
  | Mac 0.0.8 to 0.0.9 | **4.37 MB** | 50.7 zip | 34 s | 0.8 s |
  | Mac 0.0.7 to 0.0.8 | 29.77 MB | 50.6 | 55 s | 2.6 s |
  | Mac 0.0.7 to 0.0.9 | 29.94 MB | 50.7 | 44 s | 2.6 s |

  Each came out with every file the same byte for byte, also the folder of the Mac, so its signature stays what it is. Using one
  takes 17 MB of memory, making one 0.6 to 0.9 GB. The claims (6 to 12 and 5 to 38 MB) hold.
- Why one step on the Mac is seven times as large was not looked for. It is a guess that the program was built another way.
- **The other way does not work:** fetching only the blocks one does not have still brings 145 of 158 MB, as every address moves.
- **The risk** is in the ways it can go wrong, and none may end without the new version: no patch for this version, the version
  here changed, a patch that does not fit. Each has to go on with the packed file. The sum of the finished program stands in the
  signed list as today, and only that decides. A release then holds a few more files, and each takes a minute to make.

## Novas that are out already

`update/old/run.sh` builds the updater of each of the nine tags and lets it read new lists. All nine did the same:

| the list | all nine |
|---|---|
| has a gz under a new system name, before or after the old entry | update, byte for byte |
| has new fields in the entry, or beside the files | update, byte for byte |
| has the gz under the **old** system name | **take the packed file for the program** |
| has no more entry under the old system name | **say they are the newest, for ever, without a word** |
| is larger than 64 KB | refuse it |

So: `Nova.exe` and `Nova-mac.zip` stay in each release and in each list, raw, under the names they have now. New things are only
added. Then nothing changes for them, and **they fetch once more in the slow way**: a fix helps from the update after it on.
`install.ps1` needs `Nova.exe` too. A list that grows by patches has to stay below 64 KB.

What the check does not show: a real sign-in to the system, Windows and Mac themselves. It is the reading and the fetching, which
are the same lines on all of them.

## Pull request #676, Nova on a server

- **Where a fix meets it.** `update.rs`: it moves `FROM`, `KEY` and `Source::of` there, close to `Get`. `home.rs`: it changes
  `attempt` and `back`, not `keep` and `put`. `unix.rs`: `copy` gives the right to run before the name, and synced; a `keep` that
  renames instead of copying has to do the same, or a program lies there that nobody can start. `pack.py`: `SYSTEMS`.
- **It has its own `get`** (`nova-server/src/web.rs`) with the same 60 s for a whole request and a new client each time. Fix 1
  without that one would cut the server's download each minute, so both go together. Its system names are `linux-x86_64` and
  `linux-aarch64`, so a name for a gz cannot meet them.
- **It gains** from all four, most from 2: a small server has little memory. It waits an hour after a break too
  (`nova-server/src/update.rs`). It suffers from none, if its `get` changes along. The size of its program was not measured.

## Already fine

- The list each hour: 476 bytes and 3 connections. A break loses no byte. Nothing is told about the person.
- Progress is told once for each piece, 151 times: enough today. With one request it has to be told by the bytes that came.
- Checking and writing after the last byte: about 2 s for 158 MB, on this disk.
- `install.ps1` and `install.sh` use one request. On Windows it is the raw file; packed it would be 2.7 times fewer bytes. Not
  measured: there is no PowerShell here.

## How it was measured, and what it is not

- `update/serve.py` gives the files out over TLS, with two redirects and the time each takes on the real page (120, 135 and 14 ms,
  read there a few times). `update/src/bin/line.rs` is the line: it copies what TCP does (a round trip to open, a window that
  doubles, a shared queue, loss), and **is a model, not the system's TCP**. `tc netem` was not to be had here.
- `today` is Nova's own `Source::watch` with its own `get`. The other ways are in `update/src/bin/client.rs`, only for measuring.
- The five readings of a fetch lie within 3 % of each other, at 1 Mbit with loss within 20 %. Of the file already in its
  place, where the disk counts, one of five was slower: 2.6 s and 3.9 s for about 2.1 s.
- Linux, 4 cores. No Windows, no Mac, no virus scanner, which on Windows reads every byte that is written.

Again: `cargo build --release --locked -p nova-setup --bin sign`, then in `hunt/update` `cargo build --release`,
`./run.sh <Nova.exe>`, `./run2.sh <Nova.exe> <patch>`, `delta/run.sh <releases> <scratch>`, `old/run.sh <scratch>`.
