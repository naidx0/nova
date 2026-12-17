# Perf report: one command, before and after

`scripts/perf-report.mjs` measures the desktop app as it ships (the Electron host with the release `seq-bridge` and
`seqd`) and writes one JSON and one markdown table. Use it to show that a change made Nova faster, smaller or leaner:
run it on the base commit, run it on your branch, and compare.

```sh
# On the base commit (a clean checkout of main):
node scripts/perf-report.mjs --build --json before.json
# On your branch, built and measured the same way, then the table of both:
node scripts/perf-report.mjs --build --json after.json --compare before.json
```

To measure a commit made before this script existed, check it out in its own worktree and point the harness at it:
`node scripts/perf-report.mjs --root ../nova-base --build --json before.json`.

`--build` runs `cargo build --release --locked -p seq-bridge -p sequence-daemon` (with `CARGO_BUILD_JOBS=4` unless it is
set) and `npm run build --prefix desktop` (after `npm ci` when `desktop/node_modules` is missing). Without it the script
measures what is already built and warns when a build is older than the commit.

| Option | Default | What it does |
|---|---|---|
| `--runs N` | 5 | runs per timed metric |
| `--only a,b` | all | sections to run: `size`, `lines`, `seqd`, `bridge`, `app` |
| `--settle S` | 10 | seconds the app rests before an idle or after-turn memory sample |
| `--json F`, `--md F` | `target/perf-report/perf-<sha>-<time>.json` and `.md` | where the report goes |
| `--compare F` | none | a report to compare with: the table shows before, after and the change |
| `--seqd F`, `--bridge F` | `target/release/` | the binaries to measure |
| `--root DIR` | this checkout | measure the checkout at DIR (its commit, builds, `desktop/dist` and code) with this harness's drivers and fake CLIs, for a commit that predates the script |

## What it measures

| Section | Metrics | How |
|---|---|---|
| `size` | `size.seqd`, `size.seq_bridge`, `size.launch_js` (and `_gzip`, `_chars`), `size.launch_css`, `size.dist_total`, `size.js_chunks`, `size.lazy_chunks`, `size.package_total`, `size.package_app` | file bytes. The launch JS is `desktop/dist/index.html`'s module script and module preloads; `_chars` is what the 380,000 launch budget in `desktop/vite.config.ts` counts. The package is the app `desktop/package.mjs` stages from the release pair; `package_app` is Nova's own `resources/app` |
| `lines` | `lines.<area>`, `lines.total` | non-blank lines of tracked code files per crate, `desktop/src`, the desktop host files, `desktop/test` and `scripts` |
| `seqd` | `seqd.demo_delegation_wall`, `seqd.demo_delegation_inproc`, `seqd.demo_delegation_{connect,prepare,child,finish}` | `seqd demo delegation` on the fake CLIs. Wall time spans the whole process and in-process time ends at the lead's done step. Stages run from start to lead connected, from connected to delegation, from delegation to child finished, and from child finished to lead done. The report records durations only. |
| `bridge` | `bridge.boot`, `bridge.turn_first_text`, `bridge.turn_end`, `bridge.rpc_home`, `bridge.rpc_thread`, `bridge.rpc_detail`, `bridge.usage_summary` | `crates/seq-bridge/bench/rpc-bench.mjs` against the release bridge, with 2,000 usage rows; each value is that run's p50 |
| `app` | `app.window_shown`, `app.first_contentful_paint`, `app.interactive`, `app.idle_tree_ws`, `app.idle_tree_private`, `app.idle_chromium_ws`, `app.idle_bridge_ws`, `app.stream_peak_tree_ws`, `app.after_turn_tree_ws`, `app.after_turn_growth`, `app.open_long_thread`, `app.open_short_thread` | the staged app on a fresh throwaway profile per launch, driven over DevTools. `window_shown` is spawn to the page's load event, which is when `desktop/main.cjs` shows the window (it is made hidden and paints while hidden, so the page is "visible" from its first moment and its visibility timeline cannot say when it appeared). `first_contentful_paint` is spawn to the page's first contentful paint, the first frame with content presented once the window shows. `interactive` is spawn to the first frame with a visible composer, by the page's own clock; a run whose composer was already up when DevTools attached has no value. Memory is the whole process tree (browser, renderers, GPU, utility, bridge, `seqd`, never the fake CLIs) idle and after a streaming turn; the turn's peak samples the app's processes as the turn starts, every 100 ms, through one PowerShell kept open on Windows (`ps` elsewhere), and is empty when the stream ended before a sample; a click on a sidebar row to that thread's text in the page, for a 12-turn thread and a one-turn thread |

Every run uses the isolated world of `.claude/skills/verify-nova/` (a throwaway profile, home and data folder, and the
fake agent CLIs from `tests/fixtures/fake-bins/`), never a real CLI, account or network.

## Reading the numbers

Each timed metric reports its median, low, high and spread, `(high - low) / median`, over the runs. A spread over 25% is
flagged `noisy`, and so is a metric whose runs differ around a median of 0 (its spread is `n/a`): do not claim a change
on that metric from one report. The report also records the machine during each
section (free RAM, CPU busy, how many `rustc`, `cargo` and `link` processes were running), because another build on the
same computer moves every timing. Sizes and line counts are exact and run once.

Memory on Windows is the working set (pages shared between Chromium's processes count once per process, so the sum is
an upper bound) and private bytes; on macOS and Linux both are the resident size.
