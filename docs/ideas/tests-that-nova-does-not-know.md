# Tests that Nova does not know yet

For the version after 0.0.12. Under a turn that changed code Nova says how its tests stand. Where it knows nothing it says nothing, and where it is not certain it says "The tests ran" in grey. Both are right, and both could be less often so. In this order:

1. **Several things in one command.** It is what agents type most, and today no line stands under it:
   `npm run build && npm test`, `npm run lint && npm test`, `npm ci && npm test`, `npx tsc --noEmit && npx jest`, `npm test && npm run build`.
   Everything before the `&&` went well when the tests began, so the tests alone could say how they went. What writes after them takes the green away. The test for it is there and waits: `the_line_stands_where_every_part_went_well` in `crates/nova-desk/tests/read_proof.rs`.
2. **`cd` into the folder of the work itself.** `cd /the/project && npm test` is grey today, for what draws the talk does not know the folder of the session. With that folder at hand it is the same as no `cd`, and one that goes back there ends what an earlier `cd` began. A helper works in a copy, so it has a folder of its own.
3. **A measurement after the tests.** `npm test`, then `npm run bench` is grey today, for a command that is no test can write. Where git says that no file is another one since the tests began, it changed nothing they could see.
4. **Runners that nobody knows here**, so that nothing stands there: `just test`, `tox`, `python -m unittest`, `manage.py test`, `deno test`, `mix test`, `flutter test`, `php artisan test`, `bin/rails test`, `rake test`, `composer test`, `turbo run test`.
5. **The name of a test that speaks of an error.** One called `exit_1_is_said` makes each `cargo test`, nextest and `pytest -v` grey, for its line is read like "exit 1". A line that itself ends with `ok`, or has `PASS`, `PASSED` or a tick, is the name of a test and speaks against nothing.
6. **A text that tests read.** `tests/fixtures/a.md`, `src/__tests__/page.md` or `tests/docs/in.txt`, changed after the tests, leaves them green today. Where `test`, `tests`, `__tests__`, `spec` or `fixtures` is in the path it should not. This one is a green that can be wrong, so it is small and comes early.
7. **Runners whose count Nova does not read**, so that they are always grey: `go test` without `-v`, which says no number at all, and others by what they print. For each of them a real output goes into the tests of `crates/nova-agents/src/words.rs` first.
