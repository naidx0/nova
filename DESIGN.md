---
name: Nova
description: One dark, quiet window for all work with agents. Light means that something works.
colors:
  navigation: "#1a1a1a"
  nav-raised: "#222222"
  nav-chosen: "#282828"
  nav-pressed: "#333333"
  nav-quiet: "#a5a5a5"
  nav-meta: "#b4b4b4"
  nav-name: "#cdcdcd"
  nav-working: "#f7f7f7"
  black-frame: "#070707"
  black-raised: "#181818"
  black-chosen: "#222222"
  black-pressed: "#2c2c2c"
  pane-rim: "rgb(255 255 255 / 4%)"
  answer: "#ededed"
  window: "#1a1a1a"
  page: "#111111"
  box-ground: "#2d2d2d"
  raised: "#242424"
  kind: "#1e1e1e"
  chosen: "#2e2e2e"
  surface: "#242424"
  pressed: "#3a3a3a"
  words: "#f5f5f5"
  words2: "#cdcdcd"
  words3: "#a6a6a6"
  step: "#a8a8a8"
  helps: "#969696"
  twig: "#383838"
  to-come: "#484848"
  gauge: "#a8a8a8"
  gauge-all: "#8a8a8a"
  gauge-line: "#8c8c8c"
  good: "#1fb85c"
  ask: "#6ea4ff"
  ask-words: "#6ea4ff"
  link: "#9cbcf2"
  stopped: "#ff6b57"
  idle: "#999999"
  at-rest: "#7d7d7d"
  hand: "#2563d9"
  on-white: "#0b0b0b"
typography:
  title: { fontFamily: "Geist", fontSize: "20px", fontWeight: 500, lineHeight: "28px" }
  typed: { fontFamily: "Geist", fontSize: "14.5px", fontWeight: 400, lineHeight: "22px" }
  talk: { fontFamily: "Geist", fontSize: "14.5px", fontWeight: 400, lineHeight: "22px" }
  interface: { fontFamily: "Geist", fontSize: "13.5px", fontWeight: 400, lineHeight: "18px" }
  row-name: { fontFamily: "Geist", fontSize: "14.5px", fontWeight: 500, lineHeight: "18px" }
  row-strong: { fontFamily: "Geist", fontSize: "14.5px", fontWeight: 600, lineHeight: "18px" }
  work: { fontFamily: "Geist", fontSize: "13.5px", fontWeight: 400, lineHeight: "18px" }
  tab: { fontFamily: "Geist", fontSize: "13.5px", fontWeight: 400, lineHeight: "18px" }
  second: { fontFamily: "Geist", fontSize: "12.5px", fontWeight: 400, lineHeight: "16px" }
  foot: { fontFamily: "Geist", fontSize: "12.5px", fontWeight: 400, lineHeight: "16px" }
  gauge: { fontFamily: "Geist", fontSize: "11.5px", fontWeight: 400, lineHeight: "14px", fontFeature: "'tnum' 1" }
  hello: { fontFamily: "Geist", fontSize: "25px", fontWeight: 500, lineHeight: "32px" }
  knows: { fontFamily: "Geist", fontSize: "18px", fontWeight: 400, lineHeight: "27px" }
  code: { fontFamily: "Geist Mono", fontSize: "13px", fontWeight: 400, lineHeight: "22px" }
rounded:
  strip: "8px"
  tab: "10px"
  row: "10px"
  pane: "16px"
  sheet: "16px"
  box: "22px"
  pill: "999px"
spacing:
  step: "4px"
  panes: "8px"
  edge: "8px"
  group: "20px"
components:
  box: { backgroundColor: "{colors.box-ground}", textColor: "{colors.words}", typography: "{typography.typed}", rounded: "{rounded.box}" }
  tab: { backgroundColor: "{colors.navigation}", textColor: "{colors.nav-meta}", typography: "{typography.tab}", rounded: "{rounded.tab}", height: "30px" }
  tab-chosen: { backgroundColor: "{colors.nav-chosen}", textColor: "{colors.words}" }
  row: { backgroundColor: "{colors.navigation}", textColor: "{colors.nav-name}", typography: "{typography.row-name}", rounded: "{rounded.row}", height: "56px" }
  row-chosen: { backgroundColor: "{colors.nav-chosen}", textColor: "{colors.words}" }
  answer: { backgroundColor: "{colors.pressed}", textColor: "{colors.words}", rounded: "{rounded.pill}", height: "28px" }
  answer-likely: { backgroundColor: "rgb(255 255 255 / 22%)", textColor: "{colors.words}" }
  send: { backgroundColor: "#ffffff", textColor: "{colors.on-white}", rounded: "{rounded.pill}", size: "28px" }
  tile: { backgroundColor: "{colors.kind}", textColor: "{colors.words}", rounded: "{rounded.sheet}", width: "148px", height: "100px" }
---

# Native Nova design tokens

The native window tests compare these values with the theme in [tokens.css](window/src/tokens.css).

There are four looks. Night uses the original gray frame, and its values are the ones above. Black is Night with a near-black frame. Dusk takes every ground, line and glass one step up together, and its quieter words and state colors with them. Ultra black takes every ground one step down. The code keeps the names of 0.0.7: `ultra` is Black, and `black` is Ultra black. [looks.css](window/src/looks.css) has the values of both, and in each look words have at least 4.5 to 1 and signs 3 to 1. Each frame surrounds every pane with one continuous color across the tabs, rail, gaps and footer. The conversation keeps its own background in every look. Keep the selected tab and row quieter than the composer. Selected names and headings use `words`, prose uses `answer`, and timestamps and footer details use `step`. The side list separates the session name, project and device with `nav-name`, `nav-meta` and `nav-quiet`. Working names use `nav-working`. State colors keep their meaning.

Glass comes in three kinds and no fourth, the same on Mac and Windows. Small pills, the way back to the end and cards that call are clear: one sees what lies behind. The box, menus and lists that open are frosted: a color lies behind them and never a shape. Over the empty page the box has the ground that it would have if it were solid, and a little of what lies behind it shows. What is said over the box has no ground: the talk fades there in the curve of its foot (36% of the page at 18, 80% at 34, all of it at 48, which is where the box begins), and each group of words has a soft blur in the tone of the page around it, without a rim, which is not seen over an empty page. In a narrow pane it is one for the whole row. Settings, Connections, Library, Memory and Nova's own talk are deep, nearly solid. An element says its kind with a class (`glass clear`, `glass`, `glass deep`), and [tokens.css](window/src/tokens.css) has for each its fill, its filter and the light of its row under the pointer. The row that the keyboard chose is one step stronger. That light is there at once and goes out in 80 ms. Words have at least 4.5 to 1 over a white picture on each kind. All three are solid for who wants less transparency, without a graphics card and over Remote Desktop. What stands over the box has no ground of its own: the talk ends softly above it and goes on behind the box.

A row of the side list is 36, 56 or 76 high, with one, two or three lines. Its sign stands at the left, in the middle of the row, and one that rests has a small plain dot there. The time stands at the end. The sign has a word beside it, because the owner wants "legible text for waiting, running and finished, not just an icon": "Needs you", "Done", "Failed", "Waits for Explore". With one line it stands before the time, with two it begins the second line, unless what is asked or what went wrong stands there and says it itself, and with three it stands over the name. At a limit the time says it: "Until 14:20". What works has the Comb, which turns, and what was read has its dot, and neither has a word. One that waits for a helper or a command is an open hexagon with a small full cell, one at its limit an open hexagon with the hands of a clock. Both stand still. In tabs and in the slim list the shape stands alone, and the hint says the word. What the agent does at the moment is not in the list. Settled sessions have no dot and stand in the order in which they were settled, the last one on top.

Those who help a session have one flat list beside its talk, without a head or groups, and without a button in a line. Who needs the person is first, then who failed, because that waits for them as well until it is decided, then who is at work and then who is over. While more than one is at work a quiet "Stop all" stands behind the last line. A line is 38 high: sign, name, the agent's sign with the model, the computer, one word and the time. Who is done has no word, because the green check says it, and when it ended stands at the end: "11 min ago", with the time by the clock under the pointer. The program's name never stands there: until the model is known its sign stands alone. Where they ran is what the engine that ran them wrote down, never what is planned or what an agent says of itself. While all of them ran where their session did, one quiet line over the list says it once: "All on this Mac". As soon as one ran elsewhere, each line has its computer behind the model: the sign of its kind, with the small mark when it is away, and its name, or a cloud and "Cloud". The name comes first and is whole while anything beside it can give way: first the sign of the computer goes, then its sign stands in place of its name, then the words of the model go. The signs stay in one column. The name of the computer is under the pointer too, and always in the line that the keyboard is at. What nobody wrote down has no sign and is called "Not known", and while that is so of all of them, as right after the update, one line over the list says it once: "Where they ran is not known". The words of a model are whole or not there. Under the pointer stands the name and one short line for each of the newest three runs, "Opus 5.6 on Office PC, in shop, 9 min", and then "and 2 before". What it may do is there only when it may do everything or only reads. Who hears the line is told all of it. Opened it is like every session: its name, the talk, and under the box the line that every session has. No facts stand on top. Each run is one quiet line in the talk, before the first that it said or did then: the sign of its agent and "Opus 5.6 on Office PC, in shop", with all of it under the pointer. Where another model goes on, that line says so in place of the usual one. On the phone it is said in words. What was not written down is left out. One that only watches work elsewhere has the computer on which it ran itself, without an arrow, and "Follows DESKTOP" stands under the pointer, because whoever started it said so. One that works at the maker of its agent has a cloud, when its program says that. Neither is ever told as if it ran here. A guest hears none of it. One of which nothing came for a while is called "Quiet", and its sign stands still. One that waits for a command says "Waits" and has the sign that a session has for it. Only "Needs you" and "Failed" have a state color. A press opens that talk over the list as a talk like any other, and the arrow at the top left leads back. One that the session goes on without is "Set aside": in quiet words, without the red sign, and in no count of failures. Only one that had failed or was stopped can be set aside: who is put away while it works and fails later has failed. The page of one that failed within the program of its session has "Start it again" and "Carry on without it" until that is decided, and then "Start it again" alone.

With one computer, Connections has a head for each kind of thing. With more it has three by where a thing works: "Works here", "Needs the other computer" and "Needs a sign-in here", and then the computers. Each thing stands in one of them, once, with one press at most, and a row stays where it is while the pointer or the keys are at the list, except the one that the person just signed in to: it goes up at once. Over them stand the three in numbers, one press for all that is missing, and one line for what needs no sign-in. The same is a card on the first page after pairing, until it is closed. A sign-in begun there runs behind what is in front and finds out by itself that it is done, so there is no "Done" to press. A computer that is away is its sign and its short name. What goes between computers is what one sees there: names, words and results. A saved password, cookie, key or sign-in never does, so no row offers to copy one.

While a helper works, its own line and the computer under its box say all, and nothing more stands there. When it was stopped, failed, or its computer is away, one line over the box says that and how far it is: "Desk is away", "4 of 6 done, next: Prices in Spain". Behind it stands the press that lets another one go on: "Go on here" or "Go on at Studio" where there is one other computer, and it does so at once. Where there are several it says "Go on elsewhere" and opens them over the line, and what stands in the way of one stands beside its name before anybody presses. When something stands in the way of the only one, the line says what, and there is no press. The one that was stopped then says "Goes on on Laptop" and leads there, and where the files lie that it wrote. Its row is "Set aside", nobody can speak to it any more, and what it still says changes nothing. Only the list of pages that it had read before the stop still counts, since they stand behind the parts it finished. In the talk of its session nothing stands twice.

When the person takes the pairing with a computer back, what works on either of the two for the other one is stopped, also when the line between them was gone in that moment. What came until then stays. Paired again, nothing of before goes on by itself.

Some yeses only who sits at that computer can give: to lend one of its windows, or to let Nova use its mouse. A helper there waits for one without an end, and nobody answers it from here or goes round it. Over its box stands "Waits for a yes at Desk", with "Show it there" behind it, which brings its session in front on that computer. The Inbox says the same and has no answers.

A press on a step of the work leads to the very place. A file, also one of another computer, opens beside the talk. A page on which one has to sign in, a page of that computer alone and a lent window come in front on the computer that has them, and one line says so: "In front on Desk now". Nobody works in it for that, and no picture of it comes here. When there is no way there, the line says what to do: "Desk is away", "It is not lent any more", "It is on Barn. Open it there". A guest brings nothing in front.

Behind a sign in a menu, in Connections and at the head of a group in Settings lies a small box of 28, with corners of 8 and the sign of 16 in white (`signs::boxed`). Its colour goes over into a darker one and says what kind of thing it is, the same everywhere: blue for the web and services, teal for files, amber for passwords and sign-ins, slate for computers, coral for agents, violet for memory, pink for looks, green for letters and messages. The kind decides and never the row, so a list of one kind has one colour. What is somebody else's stands on a quiet grey box with its own sign. The list of sessions has no boxes.

"Set up this computer" is one sheet that stays open while things come. Each line says at its end what it has, what it brings or what came. The first press on a browser counts, the second brings, and there is no question in between. The sheet stays on its side while it grows, so nothing moves under the pointer, and what has no room rolls.

Center drawings in the answer column. A drawing wider than the column scrolls from its first item. Keep the controls beside the drawing and inside the column.

A computer is its sign: what it is, 16 wide, and with a small moon when it is away. While all work is on the one where the person sits, nothing says so. From the first session on another one on both have their sign. A name stands beside it only where two look the same, and then what the person calls it, or the part of the name that differs. The whole name is under the pointer, comes beside the sign with the keys, and is what one hears. `Desk::machine_of` decides all of that, and `signs::computer` draws it.

How full something is is a ring of 14 with a line of 2, clockwise from its top. The sign of what it counts stands before it, as a ring by itself says nothing. Its number is under the pointer and stands behind it only when it matters: that of the context from 70 % on. At the foot stand each plan, with the ring of its fullest stretch, the processor, the memory and the disk. A plan says its number from 90 % on, the disk when less than a tenth of it is free. The processor and the memory never do, because they go up and down all day and would push what stands beside them. The network has no end to be full of, so it stays a number.

## Memory

What is remembered is a page to read and no list. It begins with what is new this week, then "You", then each project, and what waits for the person's yes stands over that for as long as there is something. Each sentence is large (`knows`), and one quiet line under it (`interface`) says where it comes from and who had it last. The names in that line lead there and are a step brighter. What the engine does not know is left out, never called unknown. The names of the groups are `hello`, and there is no fourth size. One measure of about 68 letters, no cards and no lines: 4 between a sentence and its line, 28 to the next one, 64 before a group. A press turns a sentence into a field with the same letters in the same place, and one that is forgotten leaves its place as high as it was for ten seconds, with the way back in it. "Forget" comes with the pointer or the keys, beside the measure where there is room. What Nova decides and what agents may do stand far below, without a plate, because those are ways and no memory.

## Pages in an answer

A page that an agent writes into its answer looks like Nova without a word about it. [kit.css](crates/nova-pages/src/kit/kit.css) dresses bare elements and a few classes: `group`, `row`, `sign`, `card`, `two`, `three`, `numbers`, `number`, `chip`, `time`, `tabs`. All of it has no weight, so a rule of the page itself always counts. [measures.css](crates/nova-pages/src/kit/measures.css) has what such a page and the tables, cards and charts of `show` share. Change it there and both change. Colors come from the window by name, and change in a page that is open.

A page has the ground of the talk, no frame, and no place of its own that scrolls. It is as high as what is in it, up to 1200. A longer one is whole where it stands large. Where there is room, three columns and wide tables go on beyond the words on both sides. At 400 everything stands in one column.

A chart says only what is true. A bar is as high as the number on it, whether that is `1.2k`, `(50)` or `12,5 %`. Numbers of more than one kind have no height in common, so they stand there as a small table. A gap stays a gap. A line has its lowest and highest value at its side. Where something is cut, one quiet line below says so: `400 of 1000`. Sides are `inline-start` and `inline-end`, so a page from right to left needs no rule of its own.

Look at a change with the twelve pages in `crates/nova-pages/tests/pages/kit`: `NOVA_PICTURES=<folder>` and the tests `the_twelve_pages` write each in all four looks at 400, 860 and 1440. New parts belong into one of them, and into `crates/nova-host/src/page-kit.md`, which an agent reads when it asks `show` for a page.

## An answer with its sources

An agent writes `[s3]` behind what it has from the third page that was read, and `[s1 vs s3]` where two say the opposite. **In the answer one sees nothing of that.** It is as high as the same answer without a source, and stands the same.

In the line that every answer ends with (copy, how long ago, how long it took) stands one small thing more: the signs of up to three sites, one a little over the other, and `3 pages`. When two of them say the opposite: `3 pages, 2 disagree`. As quiet as the rest of that line. A page with the text of another one counts with that.

**A statement shows its number while one points at it**, or while the number has the keys: small, raised, quiet, without a ground. It has no room of its own, so it lies over the line and nothing moves for it. A press opens that page. A number that is no source leads nowhere and says why under the pointer, `Not there`, or `Not read by Nova` when there is no such page. Never a wrong page.

**One press on `3 pages`** lists them under the line: sign, title, site, a line each. The numbers stand in the words as long. Two that disagree stand next to each other and say so, each with the day that the page gives itself, for Nova does not know which is right. What could not be read, and what an agent looked up with a tool of its own, is one quiet line at the end, and one press says which. On the phone it is the same, with a tap in place of the pointer.

Who hears the window hears of each number which page that is, with nothing opened.

Nova writes all of this down itself ([sources.rs](crates/nova-model/src/sources.rs)). An address is shown without what could be a key in it, and neither an address nor a word of a page goes into a log or an error. The pictures: `pictures_of_an_answer_with_its_sources` in `window/src/talk/sources_tests.rs`.

## Questions in an answer

What an agent asks at once is one card in its answer: a fence `ask`, a question a line, with what it guessed filled in. One question is open. It lies on a lighter tone and has its control. The others are a line of 36 each, with what is filled in now at the end. The card is as high as its highest question asks for, whichever is open, so nothing else in the talk moves while one answers. "Send" is there from the first moment on, "Skip" at each question and "Not now" at the card. Only the card that the person is asked now has a white button.

Blue is what is chosen and what counts, and nothing else on the card has a color. A cell stands for a question: a line around its number while it waits, a blue one while it is open, and full with a tick once it is answered.

Sent, the open question closes into its line. The lines under it, the edge of the card and all that stands under that go up as one, in 160 ms, by hand and by key. What is left is a record. The bubble of the person says only what is not as it was guessed, question and answer in two columns. Put away, the card is one line, 44 high, and a press opens it again.

What is sent are words that an agent reads as facts, and every window reads from the same words what was answered (`nova_model::parts::Back`). A yes that gives a right and a purchase are never asked for in it, and there is no field for a password, a card or a key.

Look at a change with `pictures_of_the_card`, `pictures_of_a_card_that_is_long` and `film_of_the_card` in [card_tests.rs](window/src/shown/card_tests.rs).
