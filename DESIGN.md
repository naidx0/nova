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
  box-ground: "#262626"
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

A ribbon is a ground like one pull of a wide brush, in four hands: silk, stroke, lines and light. The class of a thing chooses its hand, and [numbers.rs](window/src/ribbon/numbers.rs) has them all. It lies on `#0b0b0c` in every look, and where words stand it sinks into that ground, so that they have at least 4.5 to 1 at the worst single dot. Beside a head of 520 and more it leaves the left free, and in a narrower one the lower 64. It is drawn once, kept while its place is there, and asks for no picture at rest. In the set up it grows: threads at first, and with each thing that is done some of them get their width, until it is whole (`ribbon::grows`). Each step is one drawing. The first one after a start has its program made beside the window, and no picture waits for that: until then its place has the plain ground, and then it fades in over it. Without a graphics card and over Remote Desktop it is stretched while the window is pulled, and drawn once when that is over. The General page of the settings has one, 148 high. It stands still while the page goes by below it, for the way out is in it. The wheel over it moves the page. In a window too low for both, less than 480 for the sheet, the head is a plain one. An empty page has one card on the ribbon of what would stand there, 260 high and at most 712 wide, with one line, one more under it and one press that begins something ([invites.rs](window/src/invites.rs)). The Library has it. It is gone with the first row, and what is empty in a part of a page keeps its quiet line. A sign over a ribbon is white with a shadow, 40 on a card and 72 on one that invites. What one sees of it, and not its box, has its middle at 73% of the width, at most half a point off.

Glass comes in three kinds and no fourth, the same on Mac and Windows. What pops up is clear, as 0.0.10 had it on a Mac, and so are small pills and the way back to the end: one sees softly what lies behind. That is so for menus, the lists of `/` and `@`, the models, the cards and the notes, and the owner chose it ("0.0.10 is good for glass on pop ups, just not settings"). On it every grey is one light one, so that it is read over white, and a lit row has white words only. A question at the box keeps a ground of its own, for what one allows is read before all else. The box one writes in is dark, and one sees a little through it (decided 53): colors at a glance, words as a hint, no letter, and a white page hardly, because quiet words are read over it. One thin edge goes evenly around it. Over the empty page it has the ground that it has where it is solid, a small dark step above the page. Round the box lies one soft ground: the talk goes on there, blurred by 12 and dimmed, behind what is said over the box and behind the computer and the numbers under it. The owner wants nothing solid there and nothing "sectioned-off": "kind of faded, like the top part", "a very nice clean blur around that area". So no word there has a glass or a plate of its own, the ground has no corner and no side that one sees, and it shows light and never a letter. It holds what is bright at a third of white (`brightness(3) brightness(0.3334)`), so that both lines are read over a white page, and leaves the colour of the page as it is. Over the box it comes in one curve over all of its width, hardly at first and then soon (4% of it at a fifth of the way, 18% at two fifths, 42%, 70%, 90%, all of it after 20, or after 32 where a line stands there), and is over soon behind the box, whose glass shows the colour of the talk. Under the box it goes out into the page at the foot of the pane, as the talk does at its upper edge over 24. For who wants less transparency the page itself lies there. Settings, Connections, Library, Memory and Nova's own talk are deep, nearly solid, and so are the card beside a session and the side list where it lies over the talk: one reads them, and "too transparent to read anything" was said of these two (decided 88). An element says its kind with a class (`glass clear`, `glass`, `glass deep`), and [tokens.css](window/src/tokens.css) has for each its fill, its filter and the light of its row under the pointer. The row that the keyboard chose is one step stronger. That light is there at once and goes out in 80 ms. Words have at least 4.5 to 1 over a white picture on each kind. All three are solid for who wants less transparency, without a graphics card and over Remote Desktop. 

A row of the side list is 36 high with one line and 76 with three. With two it is as high as what it has to say (decided 88): 36 when it rests, 58 when it works, waits, failed or is done, and 58 or 75 for a question, which has up to two lines for itself. The project and the computer stand in the second line of what works, and what is asked, went wrong or was said last has that line alone. Its sign stands at the left beside the name, and one that rests has a small plain dot there. While the pointer is in the list no row changes its height: a question shows as much as fits, and what needs less leaves the room empty. When a row grows, its new words come out as soon as the next one is off them. The time stands at the end. With one line the sign says alone how it stands, and the card and a reader have the word (decided 88). With two the second line says what is asked, what went wrong, the last words or "Waits for Explore", and a word only when there is no more to say. With three the word stands over the name behind the project: "Needs you", "Done", "Failed". "Waits for Explore" has that line for itself. At a limit the time says it: "Until 14:20". What works has seven cells that stand and a light that goes round them, and what was read has its dot, and neither has a word. The light comes out of the dot and goes over into the sign that follows, in its place. It is the same wherever a session is one of many: in tabs, in plans, on the phone. Over the box of the talk a line runs along a hexagon instead, whatever the agent does. The page of the phone still has its cells there, which show what is done. One that waits for a helper or a command is an open hexagon with a small full cell, one at its limit an open hexagon with the hands of a clock. Both stand still, also over the box of the talk, and at a limit no light runs over the words there: nobody works, and that can be so for hours. In tabs and in the slim list the shape stands alone, and the hint says the word. What the agent does at the moment is not in the list. Settled sessions have no dot and stand in the order in which they were settled, the last one on top. Under the pointer pin and settle come at the end of the line of the name, and only that line fades before them. A computer that is away is its sign with the moon at the end of that line, or in the place of the computer with three lines. Nothing takes that sign away, the buttons stand before it, and the time of what worked there says since when it is away. Its name stands on the card, and in the row only when two that are away look the same (decided 31 and 88). Who helps stands in the row as small signs, each with its own sign and colour, one over the edge of the other: up to three, and of six two and "+4" (decided 118). Over the box the same holds, and nobody has a line there who is done: only who works, waits, failed or has something for the person to decide. What a helper changed can be taken back there for a minute after it went into the project, and then in its own talk. With two lines they stand before the computer. A row stands where its last moment with the person puts it, the newest on top, in Default, in a group, in a folder, on the phone and after a new start: that moment is when they wrote there or when it asked them something, and until then when it was begun (decided 131). The engine keeps the moment. Nothing that the agent does moves a row, so what works, fails, ends or is read says that with its sign and word, and an answer does not push it down again. The head of a group, folded or open, says how many need the person and how many failed, "1 needs you" and "2 failed", in place of how many are in it, and a press on that leads to the row, the next press to the next one. Who has a place in Default goes by who needs one most, and who has one keeps it until another is begun or the person shows less. While the pointer is in the list, one that begins elsewhere waits until it leaves or has lain still for two seconds. What the person begins, puts somewhere, pins, brings back or unfolds is there at once. The card beside the list is 280 wide, 320 when somebody helps, or as wide as what is free less 8, also where a narrow window has the list over the talk. It says how the session stands with its sign, its word and how long ago, and what was read has its dot and the time without a word, then the whole question or what went wrong or was said last, and who helps, one line each with their sign, name, model, the computer where that is another one, and the time, and the name is whole while the computer and then the model can give way: up to five, and from six on four and "3 more". Then come the project, the computer, the model, or the sign of the agent alone until that is known, the changes and what is not sent. There is nothing to press in it, and after a press on the row it stays away until the pointer is on another one (decided 88). With less than 180 it does not come. Who goes through the list by key has it with each row at once, and Escape puts it away.

Over the box stands only what goes on. What is done of a plan leaves that line with its last tick, and what came of the work stands over the answer. A plan has one sign at every place: short upright strokes, one for each step, at most six, full for what is done and half lit for the one that runs. No ring stands for a number. In a window with room the plan stands at the right side of its talk, as narrow as a side gets: the first time by a press, from then on by itself, until one is closed. By itself it comes with the next message or when one comes back to that session, never in the middle of a turn, and stands there without a movement. It never takes the place of what stands there. One side shows one thing, the list of the agent or the plan with its fields. The list goes along with the step it is at, and who scrolled is left alone. Two sessions have one each while there is room for both, and each takes its width only from its own talk.

Those who help a session have one flat list beside its talk, without a head or groups, and without a button in a line, but for one that waits for room. Who needs the person is first, then who failed, because that waits for them as well until it is decided, then who is at work and then who is over. While more than one is at work a quiet "Stop all" stands behind the last line. A line is 38 high: sign, name, the agent's sign with the model, the computer, one word and the time. Who is done has no word, because the green check says it, and "11 min ago" stands at the end, with the time by the clock under the pointer. The program's name never stands there: until the model is known its sign stands alone. Where they ran is what the engine that ran them wrote down, never what is planned or what an agent says of itself. While all of them ran where their session did, one quiet line over the list says it once: "All on this Mac". As soon as one ran elsewhere, each line has the name of its computer behind the model, or "Cloud", and its sign with the small mark only when it is away. The name comes first and is whole while anything beside it can give way: first the name of the computer goes, all of it at once, then the words of the model. What nobody wrote down is left empty and called "Not known" under the pointer, and while that is so of all of them, as right after the update, one line over the list says it once: "Where they ran is not known". The words of a model are whole or not there. Under the pointer stands the name and one short line for each of the newest three runs, "Opus 5.6 on Office PC, in shop, 9 min", and then "and 2 before". What it may do is there only when it may do everything or only reads. Who hears the line is told all of it. Opened it is like every session: its name, the talk, and under the box the line that every session has. No facts stand on top, also not on the phone. Each run is one quiet line in the talk, behind what was said to it and before the first that it said or did then: the sign of its agent and "Opus 5.6 on Office PC, in shop", with all of it under the pointer, the whole folder too, and the account while there are several. What was not written down is left out. One that only watches work elsewhere has the name of the computer that it watches, and "Follows DESKTOP" under the pointer, because whoever started it said so. One that works at the maker of its agent has "Cloud", when its program says that. Neither is ever told as if it ran here. A guest hears none of it. One of which nothing came for a while is called "Quiet", and its sign stands still. One that waits for a command says "Waits" and has the sign that a session has for it. Only "Needs you" and "Failed" have a state color. A press opens that talk over the list as a talk like any other, and the arrow at the top left leads back. One that the session goes on without is "Set aside": in quiet words, without the red sign, and in no count of failures. Only one that had failed or was stopped can be set aside: who is put away while it works and fails later has failed. The page of one that failed within the program of its session has "Start it again" and "Carry on without it" until that is decided, and then "Start it again" alone.

With one computer, Connections has a head for each kind of thing. With more it has three by where a thing works: "Works here", "Needs the other computer" and "Needs a sign-in here", and then the computers. Each thing stands in one of them, once, with one press at most, and a row stays where it is while the pointer or the keys are at the list, except the one that the person just signed in to: it goes up at once. Over them stand the three in numbers, one press for all that is missing, and one line for what needs no sign-in. The same is a card on the first page after pairing, until it is closed. A sign-in begun there runs behind what is in front and finds out by itself that it is done, so there is no "Done" to press. A computer that is away is its sign and its short name. What goes between computers is what one sees there: names, words and results. A cookie, key or sign-in never does, so no row offers to copy one. A saved password does only when the person gives it: one line "From Desk" has one press, and the question comes up at the computer that has them.

While a helper works, its own line and the computer under its box say all, and nothing more stands there. When it was stopped, failed, or its computer is away, one line over the box says that and how far it is: "Desk is away", "4 of 6 done, next: Prices in Spain". Behind it stands the press that lets another one go on: "Go on here" or "Go on at Studio" where there is one other computer, and it does so at once. Where there are several it says "Go on elsewhere" and opens them over the line, and what stands in the way of one stands beside its name before anybody presses. When something stands in the way of the only one, the line says what, and there is no press. The one that was stopped then says "Goes on on Laptop" and leads there, and where the files lie that it wrote. Its row is "Set aside", nobody can speak to it any more, and what it still says changes nothing. Only the list of pages that it had read before the stop still counts, since they stand behind the parts it finished. In the talk of its session nothing stands twice.

A helper that stands in line says what is missing and how many are before it, in the same words in every list, over its box and on the page Helpers: "Waits for memory, 2 before it", "Waits for the processor", and "Waits for room" where only so many work at once. With nobody before it the number is not there, and one that waits for its plan is before nobody. Two presses stand over its box, and in a list under the pointer or the keyboard. "Start now" begins this one past the line, and where memory is missing "Other programs may get slow" stands beside it before anybody presses, with no question behind it. "Start on Desk" begins another one there with the same order, and this one steps aside. It is there only while that computer has room and the project, with several it says "Start elsewhere" and opens them, and where the place is narrow it is the sign of a computer alone. No agent has either of them. Before anybody waits for memory the agents at rest go, as many as wait, whoever rests longest first, but none that somebody looks at and none that left something running. After a kill the line stands as it stood, and whoever was at work keeps its place.

When the person takes the pairing with a computer back, what works on either of the two for the other one is stopped, also when the line between them was gone in that moment. What came until then stays. Paired again, nothing of before goes on by itself.

Some yeses only who sits at that computer can give: to lend one of its windows, or to let Nova use its mouse. A helper there waits for one without an end, and nobody answers it from here or goes round it. Over its box stands "Waits for a yes at Desk", with "Show it there" behind it, which brings its session in front on that computer. The Inbox says the same and has no answers.

A press on a step of the work leads to the very place. A file, also one of another computer, opens beside the talk. A page on which one has to sign in, a page of that computer alone and a lent window come in front on the computer that has them, and one line says so: "In front on Desk now". Nobody works in it for that, and no picture of it comes here. When there is no way there, the line says what to do: "Desk is away", "It is not lent any more", "It is on Barn. Open it there". A guest brings nothing in front.

A sign stands by itself, with nothing behind it: 16 in a menu, 18 in Connections, and none at the head of a group in Settings. Each place says what kind of thing its sign is (`signs::boxed`), and today nobody sees that. A browser shows the sign that its program on this computer has. Where there is none, its name stands alone, and nothing stands in for it, also not in a picture.

"Set up this computer" is one sheet that stays open while things come. Each line says at its end what it has, what it brings or what came. The first press on a browser counts, the second brings, and there is no question in between. The sheet stays on its side while it grows, so nothing moves under the pointer, and what has no room rolls.

What another own computer has comes first in that sheet, one line for each computer that is on, and the same line stands on the card after pairing. It says how much there is, then where to say yes, then what came. One press takes it back while it waits. The question at the other computer names who asks. Its yes has the number of what goes ("Give 184"), what hurts most when it is lost stands open on top (banks and mail), and hundreds of others are one line that opens. Each group and each thing has a tick. The question comes by itself, so the keyboard stands on none of its answers. No yes comes from afar, and none is remembered.

What one added on another computer of theirs can come over: plugins, skills, extensions and settings. First one sees all of it by kind, with what is missing here ticked, and of each what it is, where it came from and what it may do. Until the one press nothing of it is here: no file, no program, no extension. The press is the yes for what is ticked and for nothing else. What is there on both and different is never overwritten, and what came goes away again with one press for 30 days. Settings that let agents do more stand by themselves and no press for many ticks them. When the other computer goes away in the middle, what is here stays whole and the rest waits for it. A key, a password or a sign-in never comes along: such a plugin says "Needs its key here", and a command with one in it is shown as `***` and stays. An extension comes from its maker, not from the other computer. The page for it is still being drawn; `nova_desk::carry` has what it shows and what one can do there.

Center drawings in the answer column. A drawing wider than the column scrolls from its first item. Keep the controls beside the drawing and inside the column.

The foot of the window and the line under the box are words and numbers: the computer and the folder by name, "Context 16%", "5 h 48%", and "Studio is away" in words. No ring stands for a number anywhere in Nova (decided 50 and 51).

## The edge and the beat of a talk

**All of the agent begins at one left edge**, that of its words: steps, their output, pictures, lines like "The plan's limit is reached", a live picture, and the line over the box. What stands at the end of a line ends where the words may end (owner, decided 64).

**Between two things there are three distances and no other**: 6 inside a step, that is between it and its output or its picture, between lines of one list, and between an answer, its files and the line under it. 12 from one thing of the agent to the next, and from the last one to the line over the box, which is 12 over the box. 24 where a message of somebody begins or ends. They are measured from letters to letters, for the line of an answer is higher than that of a step.

A row says whose it is in `stands` ([rows.rs](window/src/talk/rows.rs)), and its distance comes from that and from what stands before it. The `match` there has no rest, so a new kind of row does not build before somebody has said which it is. No row has a distance in the sheet. Working, over, folded or opened again, two things keep theirs. What it thinks stands as a step does, for the next step takes its place. Copy and the time lie in the 24 under an answer and go when the next thing is said. Where work on code is proved they stand in that line, and it belongs to its answer: 6 under it, with 6 to what one opens there.

[beat.md](window/src/talk/beat.md) has every line of a long talk with its edge and its distances at 480, 860 and 1440, and `talk::beat_tests` compares.

## Memory

What Nova knows is shown in three ways, and a switch beside the field turns them: "Picture", "Words" and "Use". There is no color on any of them.

As a picture there is a panel for each thing that it is about. What waits for the person's yes stands first for as long as there is something, with "Keep" and "Forget" beside each sentence. After it comes what sessions were given most, and that is widest: two in the first row, three in the second, four in all after them, 304, 238 and 164 high, 10 apart. In a pane under 860 there are two beside each other, under 520 one. A panel has its name (`name`) and its sentences, what was given most first: the first one is `hello` in the first row and `title` in all others, the rest are `talk`. What was given five times in four weeks is `words`, the rest `words2`. Its ground goes from `known-high` down to `known-low`, and the field over it and the switch are `faint`. The lower end fades. There is no sign, no number and no bar. Nine stand there, and "12 more" under them. One that is put last by hand stays among the nine, and one that is taken further by key opens the list. The person can put them in an order of their own, by hand or with Alt and an arrow.

One that is pressed opens over the page: its ground grows from where it was pressed, and the words come with it. Its ground is flat, `known`. There each sentence is a line, and they go out from `words` to `words3` towards the end, where those stand that are given least. The one that somebody is at is `words`. Pressed, it is a field with the same letters in the same place, and under it unrolls where it comes from and who had it last (`interface`). The names in that line lead there and are a step brighter. What the engine does not know is left out, never called unknown. "Forget" comes with the pointer or the keys. One that is forgotten leaves its place as high as it was for ten seconds, with the way back in it, and back among all panels that way back lies over the end of its panel, which stays that long even when nothing else is on it. A sentence has at most 300 letters. From 250 on the field says how many there are, and what is too long or what the engine does not take stays in the field. Whoever goes on elsewhere, by hand or by a key, has written what they typed, and who typed nothing has changed nothing. At the right, at the lower end, lie the cards of when the sentences came, the newest in front and up to five behind it. The wheel, an arrow or a press goes through them, and "Remove" takes back what came. In a narrow pane the sentences go under them, and in one that is under 800 high too the cards come after the sentences. Under 520 the first sentence is `title` there.

As words it is a page to read: what waits, what is new this week, "You", then each project. One measure, the names are `title`, and under each sentence stands where it comes from. As use there is a wave for each name over four weeks, all by one measure, and under them the agents that had it. Where the counting began within these weeks it says since when, so that an empty wave is not read as "never used".

In the Library programs are in none of the cards. "Code" in the menu Kind shows them, and Find finds them.

What Nova decides and what agents may do stand far below, without a plate, because those are ways and no memory.

## Pages in an answer

A page that an agent writes into its answer looks like Nova without a word about it. [kit.css](crates/nova-pages/src/kit/kit.css) dresses bare elements and a few classes: `group`, `row`, `sign`, `card`, `two`, `three`, `numbers`, `number`, `chip`, `time`, `tabs`. All of it has no weight, so a rule of the page itself always counts. [measures.css](crates/nova-pages/src/kit/measures.css) has what such a page and the tables, cards and charts of `show` share. Change it there and both change. Colors come from the window by name, and change in a page that is open.

A page has the ground of the talk, no frame, and no place of its own that scrolls. It is as high as what is in it, up to 1200. A longer one is whole where it stands large. Where there is room, three columns and wide tables go on beyond the words on both sides. At 400 everything stands in one column.

A chart says only what is true. A bar is as high as the number on it, whether that is `1.2k`, `(50)` or `12,5 %`. Numbers of more than one kind have no height in common, so they stand there as a small table. A gap stays a gap. A line has its lowest and highest value at its side. Where something is cut, one quiet line below says so: `400 of 1000`. Sides are `inline-start` and `inline-end`, so a page from right to left needs no rule of its own.

Look at a change with the twelve pages in `crates/nova-pages/tests/pages/kit`: `NOVA_PICTURES=<folder>` and the tests `the_twelve_pages` write each in all four looks at 400, 860 and 1440. New parts belong into one of them, and into `crates/nova-host/src/page-kit.md`, which an agent reads when it asks `show` for a page.

## Where an answer comes from

**An answer that was looked up says so, and work on code does not.** What was done in the turn decides that, never its words: something was looked up on the web, by the agent, its helpers or Nova, and no more was written than new documents: a text, a table, a page, a picture. A file that was there before, or one of code, is work on code. The engine asks this once, at the end of the turn ([sources.rs](crates/nova-host/src/sources.rs)), and writes it down with that end. So a turn that is over never gets or loses its line. A page that was used with a sign-in is an errand and does not count.

In the line that every answer ends with (copy, how long ago, how long it took) stands one small thing more: the signs of up to three sites, one a little over the other, and `4 pages`. Where only searches are known: `2 searches`. As quiet as the rest of that line.

**One press lists them under the line**: sign, title, site, a line each. A long list scrolls by itself. What could not be read, and what was searched for, is one quiet line at the end, and one press says which. On the phone it is the same, with a tap.

**No agent hears a word about this.** Who names its pages by itself, `[1](https://...)`, or whose program does, keeps its numbers in the text: small, raised, quiet, in a line as high as any other, and a press opens that page. An answer is copied as it was written.

An address is shown without what could be a key in it, and neither an address nor a word of a page goes into a log or an error. The pictures: `pictures_of_where_an_answer_comes_from` in `window/src/talk/sources_tests.rs`.

## Questions in an answer

What an agent asks at once is one card in its answer: a fence `ask`, a question a line, with what it guessed filled in. One question is open. It lies on a lighter tone and has its control. The others are a line of 36 each, with what is filled in now at the end. The card is as high as its highest question asks for, whichever is open, so nothing else in the talk moves while one answers. "Send" is there from the first moment on, "Skip" at each question and "Not now" at the card. Only the card that the person is asked now has a white button.

Blue is what is chosen and what counts, and nothing else on the card has a color. A question has its number, without a line around it, so that 10 stands as well as 1. It is blue while the question is open, and a full cell with a tick takes its place once it is answered. On a card that was sent the head has the only one of these, and each line a quiet tick, or nothing where it was left open.

Sent, the open question closes into its line. The lines under it, the edge of the card and all that stands under that go up as one, in 160 ms, by hand and by key. What is left is a record. The bubble of the person says only what is not as it was guessed, question and answer in two columns. Put away, the card is one line, 44 high, and a press opens it again.

What is sent are words that an agent reads as facts, and every window reads from the same words what was answered (`nova_model::parts::Back`). A yes that gives a right and a purchase are never asked for in it, and there is no field for a password, a card or a key.

Look at a change with `pictures_of_the_card`, `pictures_of_a_card_that_is_long` and `film_of_the_card` in [card_tests.rs](window/src/shown/card_tests.rs).

## What proves work on code

**One line at the end of a turn that changed code, with what really ran.** At most three things stand in it, from the left edge of the answer: the tests, the numbers before and after, the lines. Each opens in place with one press or key, one at a time. No word of an agent is read for it, and no agent is asked for anything. Whether a turn is work on code is decided in one place, `Chat::proof` in [proof.rs](crates/nova-desk/src/proof.rs): it changed a file of code, or it changed any file and ran tests or measured something twice. All others keep "Done in 27 s". Where this line stands, the pages behind the answer do not.

**Tests count when nothing changed after them.** What failed and was not put right stands first and is red. A failure is put right only by the same tests or more of them in the same folder. "Changed after the tests", "No tests ran", "The tests did not end" and "The tests ran" are grey, and where nobody can know, nothing stands there. Opened: the command, how long it took, by name what failed before and passes now, and how many more.

**Green is only what is certain, else "The tests ran" stands there in grey.** Four things have to hold. A count that a known runner printed says that at least one passed: how the command ended is not enough. Nothing it printed speaks against that, not an error, not "exit 1" beneath it, and no later count makes such a line good again. Behind a `| tail` this holds for a runner itself, and not for a script like `npm test`, since nobody sees whether all of its lines are there. From the moment the tests began until the end came nothing but looking: reading, searching, git that shows or keeps, other tests, checks that write nothing into the sources (`cargo clippy`, `tsc`, `eslint`, without the switch that mends), and edits of what only people read. And they ran in the folder of the work: after a `cd` nobody knows that, also in the turns after it, for the shell of some agents stays there. Opened, it says which of these is missing. Where something with tests in it failed and Nova does not know what, nothing stands there. Twenty thousand made up turns ask that of it: `proof_storm.rs`.

**A number stands there when one command printed it before the first change and after the last one**, in lines that are otherwise the same. What tests, builds or installs measures nothing: those times are its own. Four at most, the largest change first, as bars that begin at zero. "Before" is grey and "After" blue, without praise: no green, no red, no "faster". The engine writes them down once, with the end of the turn ([proof.rs](crates/nova-model/src/proof.rs)), and guests do not get them.

**The lines** show each file with its first change, and the name of a file leads to the page of changes. In a narrow window the line breaks between two things. How long the turn took, its tokens and its model come with the pointer. The pictures: `what_proves_work_on_code` in `window/src/look_tests.rs`.
