# queue

`runLimited(tasks, limit)` in queue.js runs async task factories (`() => Promise`) with at most `limit` of them in
flight at once and resolves to their results in the order of `tasks`, whatever order they finish in. The first
rejection rejects the whole run. An empty list resolves to `[]`.

`node --test` runs queue.test.js. The tests must stay deterministic: no dependence on how long anything takes.
