# The Helpers page: a list by batches, and a board

This is the drawing to build from, and what it stands on. `final.html` is one file that needs nothing else: open it in a
browser and press everything. `pictures/overview.png` shows it at a glance. All names in it are made up.

The code was read at the preview df7e88c0. Where the code has moved
on, the code is right.

**Today** (`window/src/helpers/`) the page is one flat list: who needs you, who failed, who works, who is over. With 57
helpers, 48 of its lines are over and all look alike. Nothing says what belongs together, and an answer takes two presses.
**New:** what needs you is on top with its answer beside it, then the batch at work, then older batches with one line each.
The same helpers can be seen as a board.

**A batch** is all the helpers that one message of the person set to work, or one press on Start of a plan. Nova does not
keep that yet, see step 1.

## 1. The parts

### Head of the page
The head that every pane has (48 high). Left of "More" stands the switch, 32 high: two signs, List and Board. Their words are
the `title` and what is heard. The group is called "Show as". While nobody helps there is no switch.

### List, the default
From top to bottom:

1. **Needs you.** One block on `--raised`. First who asks (who waits longest is first), then who failed. At most 5, then
   "N more". A line has the sign, the name, how long it has waited, the question in the letters of the talk, and the
   answers. The name of its batch stands beside the name of a failed one only when that is not the newest batch.
   - Asks, with yes or no: "Yes" (white) and "No".
   - Asks, with other answers, several questions, or an answer in own words: one button "Answer", which opens its talk. The
     drawing has only yes and no. "Answer" is the word Nova has for a call and for a remark on GitHub.
   - Failed: "Start it again" and "Carry on without it".
   - Without anybody in need the block is not there.
2. **The newest batch**, always open, also when it is over. An older batch that is still at work gets the same form, under it.
   - Title: name, ring with "5 of 12", "Stop all". The ring and number count only who is done. A batch of one has neither.
     "Stop all" is there only while more than one goes on. When it is over: "11 done, 1 set aside" and "Put away".
   - Cards of who is at work, the first to begin first: up to 3 beside each other, 1 when narrow. A card has the sign, the
     name (it may take two lines), what it does now, model, computer, time, and a stop sign in its corner. With more than 6
     at work all cards are dense: name and time, then what it does, with the two signs at the end. Only the first 6 shimmer.
   - "Then <name>" at the foot of a card: who begins when this one is done. A press opens that one.
   - Who waits for one that is not at work has a row: "After <name>" and "Waiting".
   - Rows of who is over, the last one done on top: quiet check, name, what came of it, model, computer, how long it took.
     At most 8 while the batch goes on and 16 when it is over, then "N more". It never says "1 more": then that one is shown.
3. **Older batches**, under "Today", "Yesterday" and the days before. One line each: arrow, name, how it went, when it began.
   A press opens it in its place on `--kind`, with its rows and "Put away"; a second press closes it. How it went names what is
   odd first: "1 stopped, 8 done". When narrow it names only what is odd, if there is anything.
4. **"2 put away"** with "Bring back", at the very end, only when there are some.

### Board
Four columns: Needs you, Works, Waits, Done, each with its number.

- A ticket has the sign, the name, one or two lines of what it does, asks or waits for, the name of its batch when that is not the
  newest, its answers, model, computer and time.
- "Stop all" stands in the head of Works, for all who go on, of any batch. Its `title` says how many: "Stop all 6".
- Done has one line for each, under the name and time of its batch. Newest 8 (12 when narrow), then "N more". Stopped and set
  aside stand there too, with their own sign, and the number counts only who is done.
- **Narrow:** one column at a time. The four names with their numbers are a switch over it. The first one that is not empty is
  in front. "Stop all" stands behind the last ticket of Works.

### The talk of a helper
As today: it comes over the page from the right, with the arrow back. When the page is wide it can lie beside the page
instead, 500 wide, and the page is drawn in its narrow form. That is the last step and can be left out.

## 2. Three widths
By the width of the pane, never of the window (`@container pane`).

| | Pane | In the pictures | What changes |
|---|---|---|---|
| narrow | under 700 | 480 | 1 card across; no words for model and computer; answers of a question under it; a cross for "Carry on without it"; board one column |
| middle | 700 to 1000 | 860 | up to 3 cards; computers as signs; on the board all signs without words, and the cross |
| wide | over 1000 | 1440 | everything with its words |

The two limits are chosen from the drawing, not measured in Nova. When something gives way, the name stays longest, as today
(`helpers.css`, `--line-name`).

## 3. Every state

| State | Where in the list | Column | Sign, colour | Word | Time |
|---|---|---|---|---|---|
| Asks | Needs you | Needs you | `own/cell-asks`, `--ask` | Needs you | since it asked, `--ask-words` |
| Failed | Needs you | Needs you | `own/cell-error`, `--stopped` | Failed | how long it ran |
| Works | card | Works | its own sign, `signs::works` | Thinking, Reading, Writing, Testing, Working | runs on |
| Waits for another | "Then", or a row | Waits | its own sign at rest | Waiting | none |
| Just done | first row | Done | `own/cell-done`, `--good` | | how long it took |
| Done | row | Done | `phosphor/check`, `--at-rest` | | how long it took |
| Stopped | row | Done | `own/cell-stopped`, `--at-rest` | Stopped | how long it ran, none if it never began |
| Set aside | row | Done | `own/cell-skipped`, `--at-rest` | Set aside | how long it ran |

Not in the drawing, and needed in Nova:

| State | What to do |
|---|---|
| Quiet for long | A card without shimmer; its sign at rest; "Quiet" as what it does. Works |
| Its computer is away | A card with the sign at rest, and the word and time as today (since it was last seen). The computer has its mark for away. No stop sign when `can_stop` says no |
| Waits for room, or for a command | A row, or a ticket in Waits, with "Waiting" and without "After" |
| Stopped by the limit of a plan | As `Fares` says today. If the person has to decide, it is in Needs you |
| Its copy waits to be taken over | In Needs you with the button it has today in its talk |
| In a cloud, or follows a session | The sign it has today, in the place of the computer |
| Nobody wrote down where it ran | No sign, "Not known" in the title, as today |
| A guest looks at it | No button that acts. The switch works |
| On the phone | The list, narrow. Stop signs always seen, because there is no pointer |

The scenes: 57 helpers in 6 batches, 3, 1, all at work (12), all done, none. All at 480, 860 and 1440.

**Order and calm.** Today's rule stays: while the pointer is in the list nobody changes place (`State.held`). Signs, words and
times change where they are, and who moves goes when the pointer leaves. **The drawing does not do this.** An answer or a
stop that the person pressed there moves at once.

## 4. Tokens
No sheet writes a colour, a size of letters or a time of its own; a test in Nova looks. `src/helpers.css` keeps to it
too and is numbered like this table, so sizes that are missing here are there.

| Part | Letters | Colour | Ground | Corner | Size |
|---|---|---|---|---|---|
| Page | `--interface` | `--words3` | `--page` | | sides 16 wide, 10 else |
| Switch in the head | | `--words3`, chosen `--words` | `--soft`, plate `--picked` | `--r-pane`, plate `--r-pill` | 32 high, buttons 32 by 28 |
| Block "Needs you" | | | `--raised` | `--r-pane` | inside 4, under it 14 |
| Its name | `--name` | `--words` | under the pointer `--under` | 12 | inside 12 by 10, failed 8 by 10 |
| Its question | `--talk` | `--words` | | | whole, over as many lines as it takes |
| Why it failed | `--interface` | `--words3` | | | one line, whole when narrow |
| Its batch; its time | `--second` | `--words3`; `--ask-words` | | | |
| Main answer | `--name` | `--on-white` | `--words`, pointer `--row-light` | `--r-pill` | 28 high, sides 12 |
| Other answer | `--name` | `--words` | `--soft`, pointer `--soft-on` | `--r-pill` | 28 high, sides 12 |
| Quiet button (Stop all, Put away, Bring back) | `--interface` | `--words2` | none, pointer `--under` | `--r-row` | 28 high, sides 10 |
| Title of the batch | `--finds` | `--words` | | | under it 10 |
| Ring | | `--soft-on`, part `--words2` | | | 14, line 2 |
| "5 of 12" | `--interface` | `--words3` | | | digits of one width |
| Card | name `--name` | `--words`, rest `--words3`, time `--words` | `--kind`, pointer `--raised` | `--r-pane` | inside 14 14 12 16, gap 10 (narrow 8) |
| Dense card | the same | the same | the same | the same | inside 10 by 14 |
| "Then" | `--interface` | `--words3`, name `--words2` | `--under`, pointer `--soft-on` | `--r-row` | inside 7 by 8 |
| Row of who is over | `--interface`, time `--second` | name `--words2`, rest `--words3` | none, pointer `--soft` | `--r-row` | 38 high |
| Row of who waits | name `--name` | `--words`, rest `--words3` | the same | the same | 38 high |
| Day | `--interface` | `--words3` | | | over it 22, under it 6 |
| Older batch, shut | `--name`, time `--second` | `--words2`, rest `--words3` | none, pointer `--soft` | 12 | 40 high |
| Older batch, open | `--asked` | `--words` | `--kind` | `--r-pane` | inside 6 |
| "N more" | `--interface` | `--words3` | none, pointer `--soft` | `--r-row` | 38 high, board 32 |
| Head of a column | `--name` | `--words2`, number `--words3` | | | 38 high; columns 16 apart, 12 middle |
| Ticket | name `--name` | `--words`, rest `--words3`, a question `--words` | `--kind`, pointer `--raised` | `--r-pane` | inside 12 by 14, gap 8 |
| Batch over lines in Done | `--second` | `--words3` | | | |
| Line in Done | `--interface`, time `--second` | `--words2`, time `--words3` | none, pointer `--soft` | `--r-row` | 32 high |
| Ring of the keyboard | | `--words3` | | | 2, inside |

Signs are 16, of a model 14, of a computer 17, the arrow of a batch 10. New is only the sign of the board, `src/board.svg`
(three filled bars); the list has `carbon/list`. Corners of 12 have no token; Nova's sheets write them as they are.

The drawing takes its tokens from Nova's own `tokens.css` and `looks.css`. Night, Ultra black (class `black`) and
Dusk are drawn. Black (class `ultra`) is not: on a page it has the colours of Night, and only the frame is another.
`every_look_can_be_read` has to hold for all four.

## 5. All words

| Seen | |
|---|---|
| Buttons | Yes, No, Answer, Start it again, Carry on without it, Stop all, Put away, Bring back |
| Columns | Needs you, Works, Waits, Done |
| Words of a helper | those of `word_of`, unchanged |
| Lines | Then *name*; After *name*; *n* more; *n* put away; Today; Yesterday; *n* of *m* |
| How it went | *n* failed, *n* stopped, *n* set aside, *n* done, in this order, with commas |
| Nothing there | Nobody helps here yet (exists); All of it is put away; when the board is narrow: Nothing needs you, Nobody works, Nobody waits, Nothing is done yet |

| Only heard, or under the pointer | |
|---|---|
| Switch | group "Show as": List, Board. Narrow board: group "Column", each with its number |
| Helper | name, model, computer, word: "Till, GPT-6.3 Astra, Office PC, Testing" |
| Stop sign | title "Stop", heard "Stop *name*" |
| "Stop all" on the board | title "Stop all *n*" |
| Ring | title "5 of 12 done" |
| Cross | "Carry on without it" |

Times are Nova's own (`words::took_them`, `clock::short`). On a card that works the drawing counts seconds ("24 min 14 s").

## 6. Movement
What changes its place goes there from where it stood: from list to board and back, from Works to Done, from a "Then" to a card.

- Lay out once, where it ends. Then paint it from where it stood to where it is, `--slides` (160 ms) with `--lands`. Nothing
  is laid out on the way.
- On a switch the helper has its new form at once and that form sets out from the old place. Only that one is painted, not both.
- It is painted on a layer over the columns, or they would cut it. Nova has such a layer, `.carries`. Cards and tickets go over rows.
- Turned round half way, it goes on from where it is seen.
- Who has no place any more (behind "N more") goes to that line and fades. On a switch it is simply gone.
- What was not there before fades in. An older batch opens with `--unrolls`.
- With reduced motion nothing moves; everything is in its place at once.
- Only who can be seen before or after goes. With 300 helpers that is still about 30.

Use `glide.rs` (`passes`, `goes`) and `Flip` as `rove.rs` does. In the drawing, "Slow" makes it ten times as long.

## 7. What each part needs

| Part | From | Known today |
|---|---|---|
| All helpers and their order | `Desk::helpers_in_order` (`nova-desk/src/looks.rs`) | yes |
| State and word | `Helper::fares`, `word_of` | yes |
| Sign | `talk/crew.rs` `sign` | yes |
| Model, computer | `agent_and_model`, `where_it_ran` | yes |
| What it does, what came of it | `Helper.does`, `Helper.line` | yes |
| The question | `Helper.question`, `Desk::questions` | yes |
| Answer, start again, go without, stop | `answer`, `again`, `go_without`, `stop` and `can_stop` (`acts.rs`) | yes |
| How long it took | `Helper.took` | nearly: step 7 |
| The switch | `rove::several_drawn` | yes; a button without seen words still needs its `title` and `aria-label` |
| Which batch, its name, when it began | | **no**: step 1 |
| List or board, on all computers | | **no**: step 5 |
| "Then", "After" | `Step.needs` of a plan | **partly**: step 8 |
| Put away | | **no**: step 9 |

## 8. Steps, smallest first
Each can go out alone. Each begins with a test that fails; those for the page belong in `window/src/helpers/tests.rs`.

1. **Keep the batch.** Ship this first: what is not written down cannot be found later. One optional field on `Thing`
   (`nova-model/src/thing.rs`), left out of the file while empty: the id of the person's message with its first words, or the
   plan with the number of its start. Write it where helpers are made in `nova-host/src`: `tools.rs` (start, about line
   2700), `tools/afar.rs` (about 2068 and 3112), `inside.rs` (about 250), `plans.rs` (about 761). What is the person's message:
   `Chat::wish` in `nova-desk/src/chat.rs`. It is not the turn: a result that comes in begins a turn too.
   *Test:* two helpers of one message, a result between them, have the same batch; the next message has another; an old row
   without the field is still read.
2. **The list:** sections, rows, older batches, days, "N more". For old rows without a batch: a new one begins where nobody was
   started for 30 minutes, and it has the name of its first helper. The 30 minutes are a guess. *Test:* 57 helpers of 6 batches give 1 open
   section and 5 lines, and each helper is there once.
3. **Needs you, and the cards.** *Test:* a press on "Yes" in the block answers exactly that question, and its card is there. Keep
   `an_answer_goes_to_the_one_it_was_asked_by` and `no_digit_allows_what_a_helper_wants_to_do`.
4. **The board and the switch**, kept only in this window. *Test:* the four numbers are those of the list; narrow shows one column.
5. **The switch on all computers.** Follow `Act::Panels` and `Sorted`: a choice with its time on Nova's own `Thing`, and of two
   the later one counts (`nova-model/src/act.rs`, `nova-host/src/acts.rs` about 221, `nova-desk/src/panels.rs` `sorts`,
   `acts.rs` about 140 and 290, `lib.rs` about 1574). Not `taste.rs`: that is for one computer. One choice for all
   sessions. *Test:* chosen on one computer it holds on the other, and an earlier choice that comes later changes nothing.
6. **The movement.** *Test:* half way a helper is painted between both places, at the end nothing is left on the layer, and
   with reduced motion nothing moves.
7. **When it ended.** `took` is `touched - made`: `touched` moves on later, and `made` is before it really began. Keep the time
   it ended, once; begin with `ran[0].at` when it is there. *Test:* a word to a finished helper does not make it take longer.
8. **"Then" and Waits from a plan.** A step that has not begun is no `Thing`, so it comes from `Step.needs` and `due`
   (`nova-model/src/plans.rs`, `nova-desk/src/plans.rs` `frees`). A press on it opens the plan. If it needs several, it stands
   under the one at work that began last. Helpers outside a plan have no "after whom", and nothing should guess it. *Test:* a
   plan of three shows the third under the second, and as a card when the second is done.
9. **Put away**, and **Stop all of one batch.** "Put away" only hides a batch in this list: nothing is deleted, no helper is changed.
   Settled does not fit: it is for each helper, and Nova settles by itself. Proposal: a list of batch ids on the row of the session.
   "Stop all" goes over the helpers of the batch with `can_stop`. *Test:* "Bring back" gives the same list as before; "Stop all"
   leaves another batch at work.
10. **The talk beside the page when it is wide.** Can be left out.

Until step 8 there is no "Then", and Waits holds only who waits for room or for a command. Until step 9 leave out "Put away".

**Change in the same change as step 2:** `DESIGN.md`, the paragraph that begins "Those who help a session have one flat list
beside its talk, without a head or groups, and without a button in a line." It says the opposite of this page. The tests that
hold the old order and form are rewritten for the new contract, not removed.

**Keep:** only lines near the sight are laid out (`content-visibility`), a digit never allows what a helper wants to do, the
arrows go through the lines and Tab stops once (`rove.rs`), half-typed words come back with their helper, a helper is dragged from
its line, and `what_the_list_costs_while_five_write` does not get worse.

## 9. The drawing itself
Switches under the window choose list or board, width, look and scene; "One finishes" ends the next one, "Slow" slows the
movement. The address does the same: `final.html#as=board&wide=480&look=dusk&with=3`.

```
NOVA=<folder native of Nova> node src/build.mjs     # makes final.html again
PLAYWRIGHT=<folder of playwright> node src/check.cjs     # presses through every state
PLAYWRIGHT=<folder of playwright> node src/shoot.cjs     # makes the 48 pictures of the states
```

`pictures/`: `<list or board>-<scene>-<width>-<look>.png`, and `list-older-open`, `board-all-done-shown`, `list-helper-open`,
`board-helper-open`, `on-the-way-to-board`, `on-the-way-one-finishes`.

**Checked** in a headless Chromium: nobody missing or twice, nothing cut or overlapping, every button, both ways of the switch,
interrupted movement, reduced motion, contrast in the three looks. **Not checked:** anything in Nova itself, its own engine
for sheets, its speed with real helpers, a screen reader, the phone.

`src/helpers.js` shows what happens; its structure is not a proposal for the Rust code.
