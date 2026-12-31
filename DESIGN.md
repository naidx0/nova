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

A row of the side list is 36, 56 or 76 high, with one, two or three lines. Two are what it comes with. Its sign stands at the left, in the middle of the row, and one that rests has a small plain dot there. With two and three lines the time stands at the end. One line has only the name, who helps, and a computer that is away: no time and no other computer, which the card beside it says. There a session that asks or failed is 54 high and says that in a second line. Where a session is done, failed or needs the person, the sign says so and no word there repeats it. With three lines "Asks you" or "Failed" stands over the name. What the agent does at the moment is not in the list. Settled sessions have no dot and stand in the order in which they were settled, the last one on top.

Who helps a session has a sign in its row, 14 wide, four at most, one over the edge of the other, and behind them how many more there are. What one hears says it in words. Who needs the person or failed comes first with the sign for that, and with two lines the words "1 needs you" or "1 failed" stand there instead. The sign of a computer that is away is never pushed out: under the pointer it stands before the pin and the tick, a long name fades before it, a settled session has it too, and a tile has it at its upper corner. A computer that is there has no such right. The head of a group is its name and a number, without a sign or a letter before it.

Those who help a session have one flat list beside its talk, without a head or groups, and without a button in a line. Who needs the person is first, then who failed, because that waits for them as well until it is decided, then who is at work and then who is over. While more than one is at work a quiet "Stop all" stands behind the last line. A line is 38 high: sign, name, agent with model, one word and the time. Where they ran is what the engine that ran them wrote down, never what is planned or what an agent says of itself. While all of them ran where their session did, one quiet line over the list says it once: "All on this Mac". As soon as one ran elsewhere, each line says its computer behind the model. What nobody wrote down is "Not known", and while that is so of all of them, as right after the update, one line over the list says it once: "Where they ran is not known". After a switch the page and the hover say both in order: "Opus 5.6, then Sonnet 5.6", and the computer and the folder when they changed too. A guest hears none of it. One of which nothing came for a while is called "Quiet", and its sign stands still. Only "Needs you" and "Failed" have a state color. A press opens that talk over the list as a talk like any other, and the arrow at the top left leads back. One that the session goes on without is "Set aside": in quiet words, without the red sign, and in no count of failures. Only one that had failed or was stopped can be set aside: who is put away while it works and fails later has failed. The page of one that failed within the program of its session has "Start it again" and "Carry on without it" until that is decided, and then "Start it again" alone.

Center drawings in the answer column. A drawing wider than the column scrolls from its first item. Keep the controls beside the drawing and inside the column.

A computer is its sign: what it is, 16 wide, and with a small moon when it is away. While all work is on the one where the person sits, nothing says so. From the first session on another one on both have their sign. A name stands beside it only where two look the same, and then what the person calls it, or the part of the name that differs. The whole name is under the pointer, comes beside the sign with the keys, and is what one hears. `Desk::machine_of` decides all of that, and `signs::computer` draws it.

How full something is is a ring of 14 with a line of 2, clockwise from its top. The sign of what it counts stands before it, as a ring by itself says nothing. Its number is under the pointer and stands behind it only when it matters: that of the context from 70 % on. At the foot stand each plan, with the ring of its fullest stretch, the processor, the memory and the disk. A plan says its number from 90 % on, the disk when less than a tenth of it is free. The processor and the memory never do, because they go up and down all day and would push what stands beside them. The network has no end to be full of, so it stays a number.

## Pages in an answer

A page that an agent writes into its answer looks like Nova without a word about it. [kit.css](crates/nova-pages/src/kit/kit.css) dresses bare elements and a few classes: `group`, `row`, `sign`, `card`, `two`, `three`, `numbers`, `number`, `chip`, `time`, `tabs`. All of it has no weight, so a rule of the page itself always counts. [measures.css](crates/nova-pages/src/kit/measures.css) has what such a page and the tables, cards and charts of `show` share. Change it there and both change. Colors come from the window by name, and change in a page that is open.

A page has the ground of the talk, no frame, and no place of its own that scrolls. It is as high as what is in it, up to 1200. A longer one is whole where it stands large. Where there is room, three columns and wide tables go on beyond the words on both sides. At 400 everything stands in one column.

A chart says only what is true. A bar is as high as the number on it, whether that is `1.2k`, `(50)` or `12,5 %`. Numbers of more than one kind have no height in common, so they stand there as a small table. A gap stays a gap. A line has its lowest and highest value at its side. Where something is cut, one quiet line below says so: `400 of 1000`. Sides are `inline-start` and `inline-end`, so a page from right to left needs no rule of its own.

Look at a change with the twelve pages in `crates/nova-pages/tests/pages/kit`: `NOVA_PICTURES=<folder>` and the tests `the_twelve_pages` write each in all four looks at 400, 860 and 1440. New parts belong into one of them, and into `crates/nova-host/src/page-kit.md`, which an agent reads when it asks `show` for a page.
