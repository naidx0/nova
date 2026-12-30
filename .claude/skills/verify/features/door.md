# Programs at the door

## Sub-features
Open and closed, letting one in by its digits, what it may (read, ask, auto, all), taking it back.

## How to get to it
In the window: Settings, Connections. Without one: `nova door`, in a terminal of the person.

## Driving it with `nova-try.sh`
`start` is this journey: closed, `door open`, `ask Verify`, the digits stand in `nova door`, `door yes <digits> --may all`. After that:
1. `nova door may Verify read`, then `nova new …`: it starts, and the session itself may only read. A session never has more than its program.
2. `nova door end Verify`, then `nova list`: "This program may not start sessions in Nova.", exit 4. `doctor` ends with 4 as well. Afterwards `stop` and `start` for a new one.

## Gotchas
- A person says yes in a terminal. The script may because it sets `NOVA_DOOR_BY_SCRIPT`, which only a build with the pretended agent knows.
- Rights that become narrower have to hold in the turn that runs. That is where both faults were: `crates/nova-host/tests/door_faults.rs`.
