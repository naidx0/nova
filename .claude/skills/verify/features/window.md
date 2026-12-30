# What the window shows

## Sub-features
The list, the talk, the box, changes, the Inbox, settings, small pages.

## How to get to it
Start Nova. By hand on a Mac or on Windows: `cd window && cargo run --locked --features harness -- --data <new folder> --pretend`.

## Driving it with `Look:`
Tests write pictures into the folder `NOVA_PICTURES`. `grep -rn NOVA_PICTURES window/src` names them. Push with `Look: windows:window:test(<name>)`, wait for the run, then
`gh api repos/naidx0/nova/actions/runs/<run>/artifacts`, unpack `pictures-<n>` into a new folder and open them one by one.

## Gotchas
- What the window knows is `crates/nova-desk`, and that is tested here on Linux in minutes: `cargo test --locked -p nova-desk`. Only what is drawn needs a machine at GitHub.
- GitHub draws without a graphics card, so a glass is flat there and times say nothing.
- A list that scrolls hides what lies below its edge: ask for the picture of the end as well.
