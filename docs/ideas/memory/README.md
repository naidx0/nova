# The Memory page

**This is the page to build.** The owner chose it on 29 December ("1 is really nice for memory") and asked for it back on
30 December: "We actually had this design at a certain point ... try and repopulate it because it was really good." It was
finished once and never joined. What stands in the preview now was made without this drawing: its colours, its signs in
front of the names, its counts and its small bars go. Numbers 42 and 43 in `docs/decided`.

All names in the pictures are made up.

| Picture | What it shows |
|---|---|
| `one-1440.png`, `one-900.png` | The page as it opens |
| `open-1440.png`, `open-480.png`, `open-small-500.png` | One panel opened, with the cards of when its sentences came |
| `use-1440.png`, `use-480.png` | "Use": when sessions were given it, in four weeks, and which agents |

`code/` is that page as it was built then: `panels.rs`, `moments.rs`, `panels.css` and its tests. Take it, do not write
it again from the picture. Names around it have changed since; where the code of today has a better way for the same
thing, that way stays, and the look comes from here.

## The page
- On top the field "Find, or say what to remember" and beside it "Picture, Words, Use". Nothing else.
- Panels in rows with 10 between them: two in the first row (304 high), three in the second (238), then four (164).
  What sessions were given most stands first. In a row a panel is as wide as `1 + 0.5 * sqrt(used / most used)` says.
- A panel: ground `--kind`, corners `--r-pane`, 14 above and 18 at the sides, no line around it. Under the pointer `--raised`.
- In it first its name in `--name` and `--words3`. No sign, no count, no bar.
- Then its sentences, the one given most first. The first is large: `--hello` in the first row, `--title` in all others. The
  rest are in `--talk`, 5 above and below. How bright one is says how often it was given: five times and more `--words`,
  less `--words2`, never `--idle`.
- What has no room fades out over the last 64 of the panel. No "3 more" in a panel.
- What waits for a yes is the first panel, in the same greys, with "Keep" and "Forget" beside each sentence.
- Nine panels, then "12 more" under them.
- 860 and less: two beside each other, each 210 high. 520 and less: one.

## One opened
- Its ground grows from where the panel stood to the whole page (`SLIDES`, `LANDS`), the words come with it. By key at once.
- At the left "‹ Tea shop", the first sentence in `--hello`, the others in `--talk` with room between them. No boxes.
- At the right the cards of when they came, one behind the other, the newest in front: "Today  What sold", then "New",
  "Changed" with the old words struck through, and "Remove". One goes through them with the wheel, the arrows or a press on one behind.

## Use
- One wave for each name, all by the same measure, four weeks, today at the right. No colour: `--words` thin above,
  a grey that fades below.
- Under them the agents, each with its number and a bar 3 high.

## What stays from the work of today
Where a sentence comes from (in the opened panel, under the sentence, `--second`), sorting by hand and by name, "Bring
back" for ten seconds, "Tidies at night", what counts for which computer. Behind the look nothing is lost.

## When it is right
The page beside `one-1440.png` in the same window with the same names: rows, heights, letters and greys agree. Then the
other sizes, Ultra black, Dusk and light. Three pictures for the owner: the page, one opened, Use.
