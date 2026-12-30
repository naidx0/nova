# Cut off and back again

## Sub-features
The engine dies in the middle of work, the computer goes down, Nova is stopped and started, a newer one takes over.

## How to get to it
A person only sees that it is there again, with everything in its place, and that a session that was cut off says so.

## Driving it with `nova-try.sh`
1. `nova new --agent pretend --name Cut "$(printf 'say Halfway\nsleep 60000\nsay Never')"`.
2. The process of this one alone: `pgrep -f "$TRY/home.*nova serve"`, then `kill -9` it.
3. `nova-try.sh doctor` says that it does not run and ends with 3.
4. `nova start --keys-in-file`, `doctor` again: ready.
5. `nova list`: `Cut` is `stopped`, all others as before. `nova say <id> --wait "say And on it goes"`: goes on, exit 0.

## Gotchas
- Without a service manager nothing starts it again after a kill. That is right in a container, and wrong on a server with systemd: `crates/nova-server/tests/service.rs` plays that one.
- The storms do this a thousand times: `cargo test --locked -p nova-host --test all kill:: -- --test-threads=2`.
