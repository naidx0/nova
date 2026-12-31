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

A row of the side list is 36, 56 or 76 high, with one, two or three lines. Its sign stands at the left, in the middle of the row, and one that rests has a small plain dot there. The time stands at the end. Where a session is done, failed or needs the person, the sign says so and no word there repeats it. With three lines "Asks you" or "Failed" stands over the name. What the agent does at the moment is not in the list. Settled sessions have no dot and stand in the order in which they were settled, the last one on top.

Those who help a session have one flat list beside its talk, without a head or groups, and without a button in a line, but for one that waits for room. Who needs the person is first, then who failed, because that waits for them as well until it is decided, then who is at work and then who is over. While more than one is at work a quiet "Stop all" stands behind the last line. A line is 38 high: sign, name, agent with model, one word and the time. Where they ran is what the engine that ran them wrote down, never what is planned or what an agent says of itself. While all of them ran where their session did, one quiet line over the list says it once: "All on this Mac". As soon as one ran elsewhere, each line says its computer behind the model. What nobody wrote down is "Not known", and while that is so of all of them, as right after the update, one line over the list says it once: "Where they ran is not known". After a switch the page and the hover say both in order: "Opus 5.6, then Sonnet 5.6", and the computer and the folder when they changed too. A guest hears none of it. One of which nothing came for a while is called "Quiet", and its sign stands still. Only "Needs you" and "Failed" have a state color. A press opens that talk over the list as a talk like any other, and the arrow at the top left leads back. One that the session goes on without is "Set aside": in quiet words, without the red sign, and in no count of failures. Only one that had failed or was stopped can be set aside: who is put away while it works and fails later has failed. The page of one that failed within the program of its session has "Start it again" and "Carry on without it" until that is decided, and then "Start it again" alone.

While a helper works, its own line and the computer under its box say all, and nothing more stands there. When it was stopped, failed, or its computer is away, one line over the box says that and how far it is: "Desk is away", "4 of 6 done, next: Prices in Spain". Behind it stands the press that lets another one go on: "Go on here" or "Go on at Studio" where there is one other computer, and it does so at once. Where there are several it says "Go on elsewhere" and opens them over the line, and what stands in the way of one stands beside its name before anybody presses. When something stands in the way of the only one, the line says what, and there is no press. The one that was stopped then says "Goes on on Laptop" and leads there, and where the files lie that it wrote. Its row is "Set aside", nobody can speak to it any more, and what it still says changes nothing. Only the list of pages that it had read before the stop still counts, since they stand behind the parts it finished. In the talk of its session nothing stands twice.

A helper that stands in line says what is missing and how many are before it, in the same words in every list, over its box and on the page Helpers: "Waits for memory, 2 before it", "Waits for the processor", and "Waits for room" where only so many work at once. With nobody before it the number is not there, and one that waits for its plan is before nobody. Two presses stand over its box, and in a list under the pointer or the keyboard. "Start now" begins this one past the line, and where memory is missing "Other programs may get slow" stands beside it before anybody presses, with no question behind it. "Start on Desk" begins another one there with the same order, and this one steps aside. It is there only while that computer has room and the project, with several it says "Start elsewhere" and opens them, and where the place is narrow it is the sign of a computer alone. No agent has either of them. Before anybody waits for memory the agents at rest go, as many as wait, whoever rests longest first, but none that somebody looks at and none that left something running. After a kill the line stands as it stood, and whoever was at work keeps its place.

When the person takes the pairing with a computer back, what works on either of the two for the other one is stopped, also when the line between them was gone in that moment. What came until then stays. Paired again, nothing of before goes on by itself.

Some yeses only who sits at that computer can give: to lend one of its windows, or to let Nova use its mouse. A helper there waits for one without an end, and nobody answers it from here or goes round it. Over its box stands "Waits for a yes at Desk", with "Show it there" behind it, which brings its session in front on that computer. The Inbox says the same and has no answers.

A press on a step of the work leads to the very place. A file, also one of another computer, opens beside the talk. A page on which one has to sign in, a page of that computer alone and a lent window come in front on the computer that has them, and one line says so: "In front on Desk now". Nobody works in it for that, and no picture of it comes here. When there is no way there, the line says what to do: "Desk is away", "It is not lent any more", "It is on Barn. Open it there". A guest brings nothing in front.

Center drawings in the answer column. A drawing wider than the column scrolls from its first item. Keep the controls beside the drawing and inside the column.

## Pages in an answer

A page that an agent writes into its answer looks like Nova without a word about it. [kit.css](crates/nova-pages/src/kit/kit.css) dresses bare elements and a few classes: `group`, `row`, `sign`, `card`, `two`, `three`, `numbers`, `number`, `chip`, `time`, `tabs`. All of it has no weight, so a rule of the page itself always counts. [measures.css](crates/nova-pages/src/kit/measures.css) has what such a page and the tables, cards and charts of `show` share. Change it there and both change. Colors come from the window by name, and change in a page that is open.

A page has the ground of the talk, no frame, and no place of its own that scrolls. It is as high as what is in it, up to 1200. A longer one is whole where it stands large. Where there is room, three columns and wide tables go on beyond the words on both sides. At 400 everything stands in one column.

A chart says only what is true. A bar is as high as the number on it, whether that is `1.2k`, `(50)` or `12,5 %`. Numbers of more than one kind have no height in common, so they stand there as a small table. A gap stays a gap. A line has its lowest and highest value at its side. Where something is cut, one quiet line below says so: `400 of 1000`. Sides are `inline-start` and `inline-end`, so a page from right to left needs no rule of its own.

Look at a change with the twelve pages in `crates/nova-pages/tests/pages/kit`: `NOVA_PICTURES=<folder>` and the tests `the_twelve_pages` write each in all four looks at 400, 860 and 1440. New parts belong into one of them, and into `crates/nova-host/src/page-kit.md`, which an agent reads when it asks `show` for a page.
