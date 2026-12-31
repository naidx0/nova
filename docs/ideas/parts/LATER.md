# What is not built yet

For #735. How I would build each, from what was tried, so that a new session needs only a short order.

## Numbers that a person may change

The order is point 2 of 8237305475, the drawings are [the decision with money](moments/2-money-black.png) and [the week](moments/3-week-black.png).

**There is** all that reckons: `crates/nova-model/src/sums.rs` with its tests, since `aa50f096` on this branch. It reads what an agent writes (`10 to 60 by 2, *24`, `Guests * Food`), reckons what follows and writes it as the rest of the answer is written. A half of the window is in [numbers.patch](numbers.patch), over `aa50f096`: the field and the rail taken out of the card (`amount.rs`), so that a tile and a sentence can have the same ones, and three small functions for `sums.rs`. It was never built as a whole, and its lines in `card.rs` have to be done again by hand, because the card went on since.

**How it holds together**
- A new `window/src/shown/sums.rs` takes the fences `numbers` and `chart` from `parts.rs`. One state stands at `.answer`: the sums, the numbers as they are now, what was sent. A figure keeps only which part it draws. When a number moves, all is reckoned and every figure is patched in the same picture.
- It begins with the last answer of the person below it that these sums can read, else with the guesses of the agent.
- **A tile:** the name, large digits that one can type into, the unit, the rail with its two ends under it. The result with a star is blue.
- **In a sentence:** a free number is a small chip with blue digits and a thin rail as its lower edge. Pulled sideways (240 points are the whole way, it begins after 3), typed, or stepped by key. Escape gives back what it was, Enter takes it.
- **The foot:** "Drag a number, the rest follows". Once something is changed "As it was" at the left and "Send" at the right, and both only when the answer is whole.
- **Which chart:** a first column that is a stretch, a plain number or a date gives lines. Else columns, when the names have room for at least six of them in 560 points. Else bars that lie.
- **Its axis stands still while one pulls.** Its top is the highest end of the free bars, or the largest number that can come out, but at most 2.5 times the largest one now.
- **Bars** have their true height by layout, and a free one has a grip and is a slider for a screen reader. **Lines** go from edge to edge, with names and numbers at their ends, a white dot where they cross and a tint between them.
- Colours: blue for what has the star, greys by lightness for the rest, and what is compared stands narrower and darker.

**In this order:** tile, sentence and columns. Then the decision with money, with `choice` as cards. Then the week, with `from` and "As a table".

**For the films.** Party: `Guests | 10 to 60 by 2, *24`, `Food, a head | €25 to €70 by 5, *45`, a chart "Where the money goes", and a sentence with `{Guests}`. Money: `Years | *New one | Repair`, `0 to 6 | 14500 + Years * 12 * 400 | 3900 + Years * 12 * Repairs`, and a sentence with `{Repairs | €450 to €1,000 by 5, *695}`.

**Still open:** a number with more than 40 digits is to be refused in `numbers()`, and a test that `1 000 to 5 000` is read well.

**Old tests that hold** (`window/src/shown/tests.rs`): bars stand on the bottom of their field, 24 wide and in the middle of their names, nothing moves while the numbers come, a bar is never lower than 2 points, the words for a screen reader are the table, fifty parts stand quickly.

## `from`: numbers out of a file of the session

A red test for each sentence, before anything of it is there:
- Only a file in the folder that the session works in. No path or link leads out of it.
- There is a largest size, and what is larger is not read.
- A guest and a paired phone get no more than they could open already.
- "Read at 8:02" is the time of the reading.
- A file that is gone leaves the last numbers, with that time.

Also `crates/nova-model/src/name.rs`: a line with `from` is not taken out of the title of a list yet.

## What an agent draws itself, while the answer comes

Point 4 of the order. Nova has the base: `crates/nova-pages/src/shut.rs`, `window/src/pages/tiny.rs` and the kit. The three sentences about others are not written in #735 yet. This was found on public pages and in open code on 30 December, and nothing of it was run:
- **T3 Code** (MIT) does not draw while the page is written. It takes a whole page through a tool, measures it at nine widths before it shows it, so nothing jumps, and gives it its colours and letters before the first picture. Its pages can reach the network, ours cannot and stay so.
- **Grok** says that a preview is built inside the conversation and shows a large one beside the talk. It says nothing about height, colours or what a press gives back.
- **lobe-ui** (MIT) has the best way to grow: one empty page is loaded once, and what has come so far is put into it in place, so that only new pieces fade in. The unfinished end of a tag is cut off, and scripts wait until all is there.
- **To take:** that way to grow, colours and letters before the first picture, a height that never gets lower while it comes, and few kinds of press that go back, only from that page.

An answer that is nothing but a page shows its raw words in a list: `name.rs` again.

## On the phone

It has questions with a list of choices (`crates/nova-road/src/tab.rs`), and shows the new parts as the words that they are. [phone.png](phone.png) is how two answers could look there.

## From the count with real agents

Comment 8246141805 in #735. The words are in `thread.md`, `tools.json` and `fences.md`, and `tests/thrift.rs` holds how long they may be.
- "How was yesterday?" gets no numbers with what they were before.
- "I want to see it every morning" gets no page that stays.
- When somebody asks why, the reason comes before the choice.
- Titles stay short.
