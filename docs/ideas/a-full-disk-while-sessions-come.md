# A full disk while sessions come

When the disk gets full while a session of another program comes over (`docs/bring.md`), the person is told that it did not come, and
nothing of it is seen. What was already written stays in the file, unseen, until Nova starts the next time: to clear it away is a
write to the same full disk, that fails, and nobody tries again (`crates/nova-host/src/bring.rs`, `Lies::drop`).

What is missing: keep the place that could not be cleared, and try again as soon as something was written.

The test for it is there and red: `what_a_full_disk_cut_off_is_cleared_away_once_there_is_room` in
`crates/nova-host/tests/bring/read.rs`. It runs only when it is asked for, with `NOVA_SMALL_DISK`.
