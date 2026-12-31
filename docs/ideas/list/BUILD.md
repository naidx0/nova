# The list at the side: how to build it

For whoever builds it in Rust. `final.html` is the drawing, `pictures/` is what you lay beside yours. Read against `naid/0.0.11-yes` at `3bcce8e7`. All numbers are points at zoom 1. Where this text and the drawing differ, the drawing is right about looks and this text about what happens.

## What is decided

The person chooses one, two or three lines, as today (Settings, and "Lines per session" in the menu of a session). Two is what one begins with.

| Setting | Row |
|---|---|
| One | One line, always 36 high |
| Two | A row that breathes: 36, 58 or 75 high, by what it has to say |
| Three | Three lines, always 76 high |

- The card beside the list is the same for all three.
- There is no answer in the list: no Yes, no No, neither in a row nor on the card. A press on the row opens the session, and one answers there.
- A row keeps its place. A new one comes on top.

## Measures

### For every row

| What | Measure | From |
|---|---|---|
| Between two rows | 2 | `--gap` in `left.css` |
| Corner | 10 | `--r-row` |
| Left edge of the sign | 7 from the row, 15 from the list | `.stands` |
| Sign | 14 x 14 | `.stands .ico` |
| Dot of one that rests | 7 x 7, in the middle of the 14 | `.stands .idle`, `--at-rest` |
| Left edge of all words | 28 from the row, 36 from the list | padding of `.what` |
| Right edge of all words | 12 from the row, 20 from the list | padding of `.what` |
| Between things in one line | 10 | `.first`, `.works-in` |
| Name | 14.5/18, weight 500 | `--row-name`, `--words` |
| Name of one that was read | 14.5/18, weight 400 | `--row-still`, `--words2` |
| Name of one that works | `--row-name`, with the light over it | `--row-works`, `--passes` |
| Time, project, computer | 13.5/17 | `--row-second`, `--step` |
| Pin and settle | 28 x 28 each, 6 from the right | `.can` |
| Ground: at rest, pointer, open | none, `--raised`, `--chosen` | `.session` |
| Head of a group | 32 high, 12 over it, its name at 20 | `.heads`, `.head` |

A name that is too long fades over its last 14 and is gone 10 before what stands behind it (`.fades`).

### One line, 36 high

Sign, name, what is unsent, who helps, time. The sign is in the middle (top 11). There is no computer in it. No word stands beside the sign: the card and the reader say it.

### Two lines, a row that breathes

Padding 9 over and under, 5 between the lines. The name begins at 9 in every one of them, so it does not move when its row grows. The sign stands beside the name (top 11), not in the middle of the row. The buttons stand beside the name too (top 4).

| High | When | Second line |
|---|---|---|
| 36 | It rests, was stopped, is at its limit, is settled, or worked on a computer that is away now | None |
| 58 | It works | Project (`--project`), then unsent, helpers, computer |
| 58 | It waits for another one | "Waits for Prices for wholesale" (`--project`), then unsent, helpers |
| 58 | It is done and nobody read it | Its last words (`--words`), then unsent |
| 58 | It failed | What went wrong (`--stopped`), then unsent |
| 58 or 75 | It asks | The question (`--ask-words`), on one or two lines of 17. What is longer ends in "…" |

A question also stands there while its computer is away, and so do an error and a result. In a row that asks, what is unsent stands in the first line before the time.

### Three lines, 76 high

Between the lines 4. The sign is in the middle, which is the line of the name.

1. Project, and at the end one word: "Needs you" (`--ask`), "Failed" (`--stopped`), "Done" (`--good`). One that waits has "Waits for …" there and no project, because a letter or two would be left of it.
2. Name.
3. Computer, and at the end unsent, helpers, time.

### Who helps

Signs of 14, each 5 over the one before, with an edge of 1.5 in the colour of the row under them (`--window`, `--raised` or `--chosen`). Up to four are all there. From five on it is three and "+n" (`--second`, 5 behind them). The sign and colour are those that the helper has everywhere: `signs::helper` in `window/src/signs/mod.rs` with `--helper-0` to `--helper-9`. They take the place of "4 helpers". A helper that needs the person makes its session ask, as today. One that failed has its own state in its sign.

### A computer that is away

`signs::asleep`: its own sign at half strength with the moon, 14 x 14. It is always there, also under the pointer.

- One and two lines: 14 from the right, in the line of the name. The time ends 12 before it (`.first` has 26 on the right).
- Three lines: at the left of the last line, where the computer stands else.
- The name of the computer is not beside it, as everywhere (`signs::gone`), unless two that are away look alike.

While all work is on this computer there is no computer in any row. `signs::computer` and `Desk::machine_of` of issue #738 give nothing then, and are the one home for this. Use them when they have landed.

### Under the pointer

Pin and settle come at the end of the line of the name. Only that line fades before them: whole up to 72 from the right, gone at 58. With the sign of a computer that is away it is 100 and 86, and the buttons stand 34 from the right. All other lines stay as they are. With one line the helpers and the unsent sign go whole (opacity 0), or half a sign would be left.

### The card

| What | Measure | From |
|---|---|---|
| Place | 4 beside the list, its top at the top of the row, at least 8 over the foot | `.abouts`, `fit()` |
| Width | 280. In a narrow window what is free less 8. With less than 180 there is no card | |
| Ground, corner | `glass`, 14. The same as a menu, see below | `--frost-fill`, `--frost-filter`, `.about` |
| Padding | 11 over, 13 at the sides, 12 under | |
| Between its parts | 8 | |

From the top:

1. The name, whole, on as many lines as it needs: `--about`, `--words`.
2. What was asked, only when the name is the beginning of it, as today: `--interface`, `--on-glass`, two lines, 2 under the name.
3. How it stands: sign of 14, 8, the word (`--row-second`) in the colour of its sign, and at the end the time (`--second`). None at a limit, where the word is a time.
4. The question whole (`--asked`, `--words`), or its last words or what it does (`--interface`, `--on-glass`, up to three lines), or what went wrong (`--stopped`). Nothing for one that waits or is at its limit.
5. Who helps, one line each: sign, name (`--words`), what it does (`--on-glass`). Six between the lines. From six on it is four and "3 more".
6. Facts as today, `--second`, signs of 14: project, computer, agent with model, changed lines, words that are not sent. A computer that is away: "Cellar, away for 12 min".

Nothing in it can be pressed, so it keeps `pointer-events: none` and `aria-hidden`.

### What lies over the talk

The card, and the list where a narrow window has it over the talk (`.left.over`), have the ground of Nova's menus: class `glass`, which is `--frost-fill` (62% of `--frosts`) over `--frost-filter` (blur 24, `--frost-colour`), with the edge of `--opens-shadow`. Not `glass clear` and no value of their own. A little of the light behind comes through, and never a letter or the shape of a button. Only the box is something one sees the talk through.

A test has to measure that in the picture and not in the sheet, at two dots for each point: a page full of white words behind it, and the same without them, in each look.

| | At most | Measured in the drawing |
|---|---|---|
| Lightest and darkest dot of the ground, with the words behind | 6 apart, as in `a_busy_talk_is_no_shape_behind_the_box` | 2 to 3 |
| Any dot, with the words and without | 8 steps of 255 | 5 to 7 |
| The same without the blur, so that the test can fail | | 84 to 95 |

`glass_tests.rs` has all that this needs (`empty_part`, `dots`). With less transparency (`prefers-reduced-transparency`) both are solid, as all glass is.

## Words

All of them exist in `crates/nova-desk/src/words.rs` or `Entry::stands`, except the one marked new.

- "Needs you", "Failed", "Done", "Done, seen", "Stopped", "Away", "Until 14:20", "Waits for …"
- For one that works the card says what `words::sign` says: "Thinking", "Reading", "Editing", "Running". The drawing says "Working" there, because its sessions are made up.
- Time: "12 s" while it works, "now", "3 min", "2 h", "1 d"
- "Pinned", "Default", "1 needs you", "2 need you", "Show 7 more", "Show less", "Settled"
- "Pin", "Unpin", "Settle", "Bring back"
- "Words are not sent yet" and the others of `unsent.rs`
- New, on the card only: "3 more", for helpers

The label of a row for a reader stays as it is today. It says the state in words also where the row shows only a sign.

## Movement

Everything uses `--lands` and moves only `translate`, `clip-path` and `opacity`.

| What | Time | How |
|---|---|---|
| A row finds another place, or one grows and those under it make room | 160 ms, `SLIDES` | `glide::lines` before, `glide::slide` after. The words of the row that grew are there at once, and the next row uncovers them |
| A row gets lower | 160 ms | Those under it come up over what goes |
| A new row | 160 ms | Those under it make room, and it fades in |
| One is settled | 160 ms, `--row` | It goes down to "Settled" and fades, and the others come up |
| Work ends, and the Comb becomes a sign | 180 ms, `--turns` | As today |
| Pin and settle | At once, and pressable after 250 ms, `--seen` | As today |
| The card comes | 160 ms | From 28 at the left, out of the row, and fades in |
| The card goes to the next row | 160 ms | It slides there, and its words fade in |
| The card goes | 60 ms, `--goes` | It fades |

By key (`:root.by-key`), from another computer (`:root.afar`) and with less motion nothing of this moves. The Comb and the light over a name stand still with less motion too.

## What happens when

| Moment | One line | Two lines | Three lines |
|---|---|---|---|
| **A session begins** | On top of its group | The same, 58 high | The same |
| **It works** | Comb, seconds and minutes run | Project and computer in the second line | Comb |
| **It gets help** | Signs before the time | Signs before the computer | Signs before the time |
| **It asks** | Blue sign | The row opens for the question | Blue sign and "Needs you" |
| **It fails** | Red sign | Second line in red | Red sign and "Failed" |
| **It is done** | Green sign | Its last words in the second line | Green sign and "Done" |
| **It is read** | Dot, name in `--words2` | The same, and it closes to 36 | Dot, no word |
| **It settles** | It goes to "Settled" | The same | The same |

In none of these moments does a row change its place.

- **Brought back:** it returns to where it stood, by when it was begun, and the list scrolls to it.
- **Its computer goes away:** its sign with the moon comes. What worked there has a dot, and its time says since when the computer is away. With two lines that row closes to 36. One that asks, failed or is done keeps its sign and its second line.
- **Its computer comes back:** all of that is as before, at the same place.
- **The pointer is in the list:** no row changes its place or its height. Signs, words and times go on. What needs more room shows as much as fits: a question gets one line in a row of 58 and only its sign in one of 36. What needs less leaves the room empty. A new session waits, unless the person began it: that one is in front and comes at once. All of it happens when the pointer leaves, or has lain still for 2 s (`LIES` in `press.rs`).
- **The person settles, pins or folds with the pointer:** that happens at once. Settling holds all others where they are, so three can be settled with three presses in one place.
- **The pointer rests on a row:** after 300 ms without a movement the card comes (`AFTER`). At the next row it is there at once, also within 400 ms after it went (`NEXT`).
- **The pointer goes to the card:** it leaves the row, so the card goes. There is nothing to press in it.
- **A press on a row:** the session opens, and the card goes and stays away until the pointer is on another row. Drawing the row again must not bring it back: that looks like a new `pointerenter`.
- **Something grows over what one reads:** the first row in sight stays where it is, and the list scrolls by as much.
- **Keys alone:** Tab comes to the list once, at the open session. Up, Down, Home and End go through rows and heads. Right goes to pin and settle, Left goes back. Enter opens, and the keyboard stays there. The card comes with the row at once and goes with Escape or when the keyboard leaves the list.

## The order

Today `Desk::regroup` in `crates/nova-desk/src/groups.rs` sorts by `rank`, then by the last word. That is what makes rows jump.

- **Who is shown stays as today:** `rank`, `FEW`, `AT_WORK`, `RESULTS`, the cut to the folders and "n more".
- **In which order they stand is new:** by `made`, the newest on top, then by `id`. The same in own groups and in folders. No new state is needed, and each computer has the same order.
- **Who was shown stays shown** until "Show less" or the next start. Else a row would vanish from its place because somebody read it.
- Pinned ones stand as today: over all groups, in the order in which they were made.
- `hold` stays. One without a place in it is left out until it ends, unless it is in front. Today it stands at the end and pushes all groups below it.

## Files

| File | What changes |
|---|---|
| `crates/nova-desk/src/groups.rs` | `regroup()`: order, who stays shown, what is new under `hold` |
| `crates/nova-desk/src/list.rs` | Nothing in `Entry::stands`. `who_helps` stays for the reader |
| `window/src/left/mod.rs` | `one()`: the lines. `tall()`, `wide_row()`, `visible()`, `long()`: a height for each row. `keys()`: the card |
| `window/src/left/card.rs` | The state with its sign, the whole question, the helpers, narrow windows, keys |
| `window/src/left/left.css` | Rows that breathe, what fades under the pointer, the sign of who is away, the card |
| `window/src/left/unsent.rs` | Nothing. Its sign stands before the helpers |
| `window/src/signs/mod.rs` | A row of small helper signs, out of `helper()` |
| `DESIGN.md` | The paragraph "A row of the side list is 36, 56 or 76 high …", with each piece |

The slim list, the pages under the line, Settled, drag, rename, menus and Find stay as they are. Settled rows have no sign and one line with One and Two, three with Three.

## Pieces, the smallest first

Each can be joined alone, and the list is whole after each. Every piece begins with a test that fails. Window tests go to `window/src/left/tests.rs`, those of the order to `crates/nova-desk/tests/sees.rs`.

1. **Less motion holds.** The rules for less motion and `:root.afar` say `.busy .name`, which is weaker than the `.busy .name:not(.parted)` that starts the light. So the light goes on.
   *Red:* with less motion, no name of a row at work has an animation.
2. **Only the line of the name fades under the pointer.** `left.css` alone.
   *Red:* with two and three lines, the pointer on a row leaves its computer, time and word whole.
   *These ask for the old way and change with it:* `under_the_pointer_nothing_is_left_of_the_computer`, and what `no_word_of_a_session_is_under_what_one_can_do_with_it` says of the second line.
3. **The sign of a computer that is away stays.** It leaves `.far` and the end of the line and gets its own place.
   *Red:* with one, two and three lines it is seen with the pointer on the row, and no button lies over it.
4. **Helpers are signs.** `signs::crew(doc, at, &helpers)`, in place of `.how-many`.
   *Red:* two helpers are two signs in their own colours, seven are three and "+4", and the label still says "7 helpers".
5. **The card says how it stands, the whole question and who helps.** Its times stay.
   *Red:* a question of three lines is whole on it, and each helper has its line. After a press it does not come back on the same row.
6. **The card in a narrow window.** `now()` asks for 180 of room and not for `!narrow`.
   *Red:* at 480 with a list of 280 it is 180 wide, and with a list of 340 it is not there.
7. **Nothing is read through the card or the narrow list.** They have `glass` already, so this may be a test alone.
   *Red:* it finds the words when `backdrop-filter` is taken away. Then the measure above, with 1440 and 480.
8. **The card comes by key.**
   *Red:* Down on a row brings it without movement, Escape puts it away.
9. **A row keeps its place.** `regroup()` alone.
   *Red:* one that asks, fails, is done and is read stands at the same place after each. A new one is on top.
   *These ask for the old order and change with it, in a commit of their own:* `who_stands_still_is_on_top_then_five_results_then_who_works_and_older_results_wait_behind_more` (who is shown stays, the order goes), `a_result_nobody_has_read_stands_over_what_works_until_the_person_looks_elsewhere`, `a_list_stands_still_for_a_pointer_only_as_long_as_that_moves` (needs a new session as its reason to move). Search for more: these are the ones I found by reading.
10. **What is new waits for the pointer.** `hold` in `regroup()`.
   *Red:* with the pointer in the list one begins elsewhere, and no line moves. When the pointer leaves it is on top. One that the person begins is there at once.
11. **Each row has its own height.** `high(nova, line)` in place of the one number, in `visible()`, `long()`, the key of `sync_items` and `--tall`. It gives 36, 56 and 76 as before, so nobody sees a change.
    *Red:* a list of 60 with two heights, given by the test, has each line under the one before, and scrolling to the last shows it whole.
12. **Rows that breathe.** Two lines only. The height is 36, 58, or measured by the kit for a question (`sync_items` takes 58 as its guess and keeps what it measured). While `hold` is on, `high` gives what it gave before.
    *Red:* 36 at rest, 58 at work, 75 with a long question. The top of the name does not move from one to the other. With the pointer in the list no height changes.
    *Changes with it:* `a_row_that_is_my_turn_says_the_thing_itself_and_the_project_is_back_once_it_is_read` (once read there is one line), and the tests that measure 56.
13. **The words of the rows.** With one line no word beside the sign. With two lines no "Done" before the last words. With three lines "Waits for …" alone in the first line.
    *Red:* the row shows none, and the label and the card say it.
    *Changes with it:* `every_state_that_one_waits_for_has_its_word_in_the_list_and_for_a_reader`. Change `DESIGN.md` with it.

After 11 and after 12 measure 2,000 sessions, which has to be as smooth as before (issue #738).

## Settled since the drawing

- **With one line no word stands beside the sign.** `DESIGN.md` still asks for one ("not just an icon"). The drawing is the newer word, so that sentence changes with piece 13. The card and the reader have the word.
- **Who was shown stays shown** until "Show less" or the next start.
