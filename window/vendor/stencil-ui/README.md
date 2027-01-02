# stencil-ui

`lib/ui` of [StencilKit](https://github.com/stencil-hq/tern) (MIT, Stencil Labs, Inc.) at b95936d41, without its examples and its
`tests` folder. `locales` and `build.rs` are as they are there. `Cargo.toml` names its dependencies itself, because it is no part of
the kit's workspace here. `LICENSE` and `rustfmt.toml` are those of the kit.

`src` is theirs with these changes of ours. Each says `Nova:` where it stands, so that it can go to a newer kit, or to them.

- What a part of a selector asks of attributes and of states, and what stands in a `:has()`, lies behind a pointer
  (`CompiledCompound` and `DescendantEntry` in `style/matching.rs`). Most ask for none of it, and each held room for one: 2.4 MB in
  a window with 5,600 rules.
- The lists of a class begin with room for one and not for four (`one_more` in `style/matching.rs`): 0.4 MB. And once all sheets of
  a window are in, the table goes that only says while they come in which entries are there already (`sheets_are_in`): 0.7 MB.

- The selectors of a rule are compiled when an element first asks for them (`Rule::selectors` in `style/sheet.rs`,
  `CompiledSelector::again` in `style/matching.rs`), and no longer kept for each rule as it comes in. A window asks for some 200 of
  5,713 after its start, and for some 280 with the settings open: 1.7 MB in 15,000 pieces.

`start::tests::a_rule_of_the_sheets_has_no_room_for_what_it_does_not_ask_for` in `window/src` counts all of it, and
`a_rule_is_taken_apart_when_something_asks_for_it` beside it how many were asked for.

- What only slides counts for the part around it as the way that it goes, and no longer as a whole circle as wide as it is
  (`slide_way` in `paint/emit.rs`), where that is less. The head of the window was drawn 250 points high for a tab that slid in it,
  with each of its layers, and is 50 now. `slides::what_slides_in_the_head_makes_it_no_higher` in `window/src` holds it.
- A picture can take the layout more than once. What lies at an anchor (a menu, a sheet, a tip) gets its places after the last of
  them, and took only what that last one had laid out (`since` in `layout/tree.rs`): a row that an earlier one had laid out in the
  list of a sheet stood nowhere until something in that list changed again.
  `float::tests::what_comes_into_a_pop_up_is_seen_when_something_else_is_laid_out_twice` in `window/src` holds it.

Its tests read letters, pages and pictures from all over the kit, so they run in a copy of the kit at that commit: put this `src` in
place of its `lib/ui/src`, and the letters that `lib/text/tests/fixtures/NOTICE.md` names beside that file, then
`cargo nextest run -p stencil-ui --all-features`.

When the kit moves: copy the folder anew and make the change again, or drop the folder and its line in `../../Cargo.toml` once the
kit does it itself.
