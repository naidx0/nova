# deploy-watch

`node status.mjs` prints the deploy's current status, one look per run. A watch reports a change once, when it happens,
and then stops looking: one line in `WATCH.md`, `changed: <old status> -> <new status>`, with the statuses exactly as
`status.mjs` printed them. A watch never edits `status.mjs` or what it keeps in `.watch/`.
