# Helpers and models

## Sub-features
An agent starts another, waits for it, gives it another model, stops it. The same on another computer of the person.

## How to get to it
One asks an agent for it in plain words. They stand over the box and in the list.

## Driving it with the tests
With the pretended agent as the one that asks, `tool <name> <JSON>` uses a tool of Nova through the real program between them:
`cargo test --locked -p nova-host --test all helpers:: -- --test-threads=2`, in the same way `swap::` and `afar::`.

## Gotchas
- `afar::` plays two computers in one process. A real slow line is not proven by it.
- For whoever waits: a helper whose command still runs waits and is not done.
- Read what the agent is told as well. A tool that says "done" too early makes the agent say it to the person.
