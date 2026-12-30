# What the window shows

## Sub-features
The list, the talk, the box, changes, the Inbox, settings, small pages.

## How to get to it
Start Nova. By hand on a Mac or on Windows: `cd window && cargo run --locked --features harness -- --data <new folder> --pretend`.

## Driving it with `Look:`
Tests write pictures into the folder `NOVA_PICTURES`. `grep -rn NOVA_PICTURES window/src` names them. Push with `Look: windows:window:test(<name>)`, wait for the run, then
`gh api repos/naidx0/nova/actions/runs/<run>/artifacts`, unpack `pictures-<n>` into a new folder and open them one by one.

## How words come
- `Look: windows:window:test(how_an_answer_comes)` gives a table of ten ways to send, each before and now: `window/src/tests/flows.rs`.
- On a real computer, with real agents: make an empty folder `pieces` beside `nova.db`. Within ten seconds Nova writes numbers there, never a word: `<agent>.txt` (`words 26 120`: letters, ms since the piece before, a turn at a time when it is over) and `pictures.txt` (`piece 26 120 210`: the same and ms until its last word is drawn; `pictures 60 17`: in one second, and the longest ms between two). Delete the folder and it stops.

## Gotchas
- What the window knows is `crates/nova-desk`, and that is tested here on Linux in minutes: `cargo test --locked -p nova-desk`. Only what is drawn needs a machine at GitHub.
- GitHub draws without a graphics card, so a glass is flat there and times say nothing.
- A list that scrolls hides what lies below its edge: ask for the picture of the end as well.
