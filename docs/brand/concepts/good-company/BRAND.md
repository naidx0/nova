# Good Company: brand rules for agents

Status: adopted Nov 19 2026, the brand and UI source of truth for the whole app.
`docs/brand/edition-3` (Sky) was superseded and removed.

## How to use this file

1. Read the priority order. When two rules pull apart, the higher one wins.
2. Take values from `tokens.json`, Pilots from `pilots.json` and icons from `icons.json`. Never
   retype a hex, redraw a path or invent an icon.
3. Build type from the table in section 5, gaps from section 6 and components from section 16.
   They are px at 1x. A value that is not in those tables is wrong.
4. Before you call a screen done, run the eight checks at the end, in light and in dark.

## Priority order

1. Clarity for the person reading. A clear plain screen beats a branded unclear one.
2. Accountability: who did it, who allowed it, what happened.
3. Sky means "needs you". Protect that meaning before any other use of colour.
4. Less is more: black and white, space and type, before colour, boxes, icons and decoration.
5. Pilots and people are the only colour on a product screen.
6. Everything else in this file.

## Four surfaces

Nova has four places to talk, each with its reference. Never blend them (owner, Nov 23 2026).

- **Channel** works like Slack or Discord: a conversation among people. AI is not native here. Someone calls a Pilot in,
  and a coding thread can start from the channel. Each sender's run shows their face and name.
- **Coding thread** works like T3 Code. It is made on a computer, in a folder, and you work with the model in a text and
  answer loop. Others can join and send; their messages go in as the main user's, with a small pill naming who typed.
  Your messages are bubbles on the right, answers are plain text, and "Worked for" starts collapsed.
- **Pilot chat** works like GrokBot first, then Reason: a direct message with one Pilot.
- **People DMs and group chats** work like Instagram or X direct messages: personal chats with one person or a
  group. You can call your Pilots into a group chat.

"Computer" is the one word for where work runs (not sandbox, device, place or This Mac).

"Guest" is the one word for someone who joined through a link and is not trusted: not a friend, a teammate or one of
your own computers (owner, Nov 24 2026). A guest's prompts wait for your approval. Their held prompt card says "Guest"
beside who asked, in meta type (12 / 16, third text): a word, never a pill, a colour or an icon. Never call them a
visitor, an outsider or "untrusted".
A guest link lets one person in at once and lasts 24 hours. The Add people menu row reads "Copy guest link". Its toast
reads "Guest link copied. It lets one person in for 24 hours; their prompts wait for your OK."

## Rules

### 1. White or black, with one grey
- MUST build light surfaces from ground `#ffffff`, sidebar `#fafafa`, grey `#f5f5f5` and selected
  `#ececec`, with text `#141414`, second text `#525252` and third text `#6b6b6b`.
- MUST build dark surfaces from ground `#121212`, sidebar `#0e0e0e`, grey `#1f1f1f` and selected
  `#262626` (Reason's computed dark, owner Nov 27 "dark mode like Grok"; were `#0c0c0c`, `#101010`,
  `#191919`, `#222222`), with text `#f5f5f5`, second text `#b0b0b0` and third text `#8a8a8a`. The sidebar is the
  darkest layer, a step under the page (owner, Nov 28 2026, Grok's layers; it was Reason's `#141414`).
- MUST use neutral greys only. NEVER use cream, beige, a warm grey or a blue-grey.
- MUST use ink, sky or peach at 70, 50, 30 or 10% when a lighter step is needed outside the product.
- NEVER use peach in the product. It lives in the sky plates only.
- Because: people read threads all day, and a neutral page is what lets one colour carry a meaning.

### 2. Sky means it needs you
- MUST show the signal as a dot (8 px, with a 3 px halo of the same colour at 28%) or a count pill,
  placed beside the words that say what is needed.
- MUST keep it to the two places people scan: a sidebar row (an unread count, a mention, a row
  that waits for you) and the digest.
- NEVER put a status dot of any colour on a mark, a ticket, a card or a message. Those say it in
  words. The one that waits for a person carries the `alert-circle` icon.
- NEVER fill a card, a banner or a button with sky, and never highlight a sentence in a thread.
  One exception (owner, Nov 20 2026): an approval, the one card that waits for you, keeps its light
  grey and takes the signal only as its hairline, at 35%.
- NEVER let the signal stand alone. Sky on white is 1.9 to 1, so words or a number always go with it.
- MUST use deep sky `#0b63bd` for links, mentions and focus on light, and sky itself on dark.
- MAY let each person choose their signal in Settings: sky (default), peach `#ffb894`, grass
  `#3fc27a`, tangerine `#ff9a4d` or none (ink). The whole product follows the choice. Read the
  colour from one variable; never hardcode sky in a component.
- Because: if the signal is everywhere, nobody looks when it matters.

### 3. Colour belongs to Pilots and people
- MUST keep Pilot colours flat and solid. A Pilot can wear any colour; `pilots.json` holds the
  default each one ships with.
- NEVER fill a button, banner, chart or thread surface with a Pilot colour.
- MAY tint the person's own bubble with the Pilot's colour at 10% in a one-to-one thread with that
  Pilot. Nowhere else.
- MAY tint a diff line: added lines with the done colour at 13%, removed lines with the trouble
  colour at 11%. That is the only other colour in a thread.
- SHOULD avoid two Pilots of one colour in the same room.
- Because: a patch of colour on screen then always means someone is there.

### 4. The logo is the name, and the n has eyes
- MUST use the files in `logo/`. Never retype the word in any font.
- MUST pick eye colour by ground: sky eyes on paper and on night; white eyes on sky and on the day
  sky plate.
- MUST use `nova-icon-day.svg` as the app icon and `nova-icon-night.svg` in dark contexts.
- MUST use `nova-eyes.svg` (two pills on a sky tile) for the favicon and at any size under 32 px.
  The eyes are also the typing and loading indicator.
- MUST keep clear space of one o on every side. Smallest wordmark is 64 px wide. Live from 40 px.
- NEVER stretch, tilt or recolour the letters, and never set sky letters on paper.
- NEVER set a heading in the logo's typeface. The logo is the one playful thing in the system.

### 5. Type: three colours, three weights, five sizes
- MUST set headlines, big numbers and Pilot names on a badge in Funnel Display 500, tracking -3.5%.
- MUST set everything people read and press in Inter (owner, Nov 23 2026: Inter Tight, the first cut, read narrow
  and vertical; Inter is the wider one). Geist Mono is for the record: receipt
  lines, labels, code, time and money, with tabular numbers.
- MUST rank a line by colour first, weight second, size last. If a line needs to stand out, make it
  text instead of second text before you make it bigger.
- MUST use only these product sizes: 12, 13, 14, 15 and 17. Funnel Display appears at 26 and up,
  once per product screen at most. Settings' page title is 20, the one size off this list (owner, walk Nov 29 2026:
  "Settings is okay, but I'd like it a little bit bigger", then "I can't really tell if it got bigger").
- MUST use weight 400 to read, 420 to scan, 500 to name or to press (Max, Nov 25 2026, after his Nov 22 walk:
  "everything reads bold"; the kit draws these, `typeface::roles_follow_the_good_company_table`). Headings stay
  visibly heavier than body. 600 is left only where the kit still draws it: a plan's name and an item's name. No
  other weights.
- MUST write in sentence case. Capitals appear only in mono labels. NEVER set text under 12 px.
- MAY let each person set the text size in Settings, Appearance: Small, Default or Large (owner, Nov 24 2026; the
  middle word was Medium). The table below is Default. Small draws every role at 0.957 of it (13.4 over 14) and Large
  at 1.143 (16 over 14), so a message reads 13.4, 14 or 16. Line heights scale with the size and round to a whole
  px. Icons, faces, row heights, gaps and corners do not scale. NEVER offer a fourth size or a slider.

| Role | Font and weight | Size / line | Colour |
|---|---|---|---|
| Screen title (in the top-bar pill) | Inter 500 | 14 / 18 | Text |
| Page title (a page's head) | Inter 420 | 17 / 24 | Text |
| Settings row label, Settings rail row | Inter 400 (the rail 420) | 15 / 24 | Text |
| Pilot name on a badge or in Details | Funnel Display 600 | 26 / 28 | Text |
| Message and answer | Inter 400 | 14 / 20 | Text |
| Sender, Pilot name in a row | Inter 500 | 14 / 18 | Text |
| Sidebar row | Inter 420 | 14 / 18 | Second text; text when selected or unread |
| Working line | Inter 500 | 14 / 18 | Third text |
| Button | Inter 500 | 15 / 15 | Text, or the ground colour on a filled button |
| Mark | Inter 500 | 13 / 16 | Text |
| Chip | Inter 500 | 13 / 16 | Second text |
| Step of a run | Inter 420 | 14 / 18 | Third text |
| Meta, time, a Pilot's last line | Inter 400 | 12 / 16 | Third text |
| Section name (sidebar, Search, @, a menu's groups) | Inter 420 | 13 / 18 | The head ink (rule 15) |
| Section head in a side pane (Details) | Inter 420 | 14 / 18 | The head ink (rule 15) |
| Label | Geist Mono 500, caps, +7% | 11 / 14 | Third text |
| Code, numbers | Geist Mono 400 | 13 / 20 | Text |
| Code block (Reason's code line) | Geist Mono 400 | 13 / 22 | Text |
| Version, build | Geist Mono 400 | 12 / 16 | Third text |
| Question (onboarding, New Pilot) | Funnel Display 500 | 26 / 28 | Text |
| Row action ("Add provider") | Inter 500 | 14 / 18 | Text |
| Plan name, small button | Inter 600 | 13 / 16 | Text |
| Placeholder | Inter 400 | 14 / 20 | Third text |

#### The hierarchy, after Reason (walk-r2 lane R, Nov 27 2026)
Measured on demo.reasonmachines.com (computed styles, `~/dev/lanes/reason-ref/live/NOTES.md`), set in our faces.
- MUST draw a screen on four sizes and no more: 17 for a page's title, 14 for what is read or named (a message, the
  top-bar name, a sidebar row, a menu row), 13 for what sits under it (a section name, a status line, code), 12 for
  meta (a time, a day stamp, a Settings section label, a subline). Settings is a step bigger (rule 5): its title 20,
  a row 15 over a 14 description.
- MUST pair each size with one line: 17 on 24, 14 on 20 for prose and 18 for a row, 13 on 18, 12 on 16, code on 22.
- MUST keep 400 for what is read (prose, a Settings row and its description), 420 for what is scanned (sidebar, menus,
  the page title) and 500 only for a name or a press (the top-bar name, a sender, a button).
- MUST rank a row's two lines by colour first: a Settings row's title is 15 in text, its description 14 in second
  text, one step under it. A value that must fit one line in a narrow window (a device's wait) MAY drop to 12 in third
  text.
- MUST keep a menu Reason's size: rows 32 high with corners 6, labels 14 (`menu::REASON` in the kit). The chosen model
  is a check at the row's end, with no fill. A key is a quiet hint, not a chip.
- MUST keep the model menu one width whatever the highlighted model offers: the reasoning column holds its place
  while any listed model has levels, and stands empty for a model with none; a list with no levels at all has no
  column, and its rows take the width.
- MUST keep our three text colours. Reason's dark text is white at 90, 52 and 40%; ours stays at AA (rule 15).

### 6. Space: measured, round, soft and flat
- MUST space from the scale 4, 8, 12, 16, 24, 32, 48, 64, 96. No gap off the scale. Every edge
  lands on a 4 px grid.
- MUST use these gaps: 8 inside a group, 24 between groups, 48 between sections; 16 between turns
  in a thread (Reason's, walk-r2 lane R; was 24); 12 between a working line and the answer under it; 10 between an icon and its word.
- MUST use corners of 10 (sidebar row, small field), 12 (card, settings group, menu: Reason's,
  walk-r2 lane R; were 20, 16 and 16), 16 (input, code block, ticket), 18 (bubble), 20 (approval,
  receipt, window) and a full pill (buttons, marks, chips, composer, search, the top-bar name).
- NEVER use a shadow in the app. The one exception is something that floats over the page (a menu,
  a hover preview): 0 6px 18px, ink at 8% (owner, Nov 19: lighter than the first cut's 0 10px 26px at 16%).
- NEVER put a box inside a box. Hairlines are 1 px, ink at 8% (white at 8% on dark).
- MUST keep one left edge per column, and a reading column of 680 at most. A coding thread is the one exception: its
  column and chat box are 800 (736, T3 Code's 46rem, until Nov 24 2026), since code, diffs and tool lines need the width (Max, Nov 23 and 24 2026).
- Because: room and alignment group things faster than borders do.

### 7. A Pilot is one outline with two pill eyes
- MUST define a Pilot as an open-bot-avatar version 1 definition: one chunky outline in a 100 by
  100 box, geometry inside 8 to 92, eyes on its widest flat part.
- MUST render Pilots with the engine (`renderAvatarSvg` or `mountAvatar`), never as a traced image.
- MUST draw every cast Pilot as the house tile: one flat continuous-corner square, the same for all, told apart by
  its eyes and its colour (`native/kit/src/marks/house.rs`, Nov 29 2026). It reads at 20 px.
- MUST put paper-coloured Pilots on an ink tile, or recolour them on light, and ink-coloured ones
  the other way round on dark.
- NEVER add mouths, arms, gradients, outlines, shadows or a human face.
- SHOULD use the three moods as states: idle (waiting), thinking (a run is live), happy (one beat
  after a good result).

### 8. Badge, mark, receipt
- MUST show a badge when a Pilot's name is opened: name, job, the model it runs on, its autonomy
  level, when it joined.
- MUST show a mark wherever a decision was made. A mark is a grey pill with a few words in Inter
  Tight 600, ink on grey, every one. No dot and no colour: the words carry the meaning.
- MUST start the mark that waits for a person ("Needs your OK") with the `alert-circle` icon. No
  other mark has an icon.
- NEVER print who or when on the pill. Show them in a tooltip on hover, on keyboard focus and on a
  tap. The same facts MUST also be on the receipt.
- NEVER put a number on a mark. One mark per card.
- MUST end every run with a receipt: what was done, what was skipped, time and cost, who approved.
  A receipt is a rounded card with one hairline and no shadow, and it ends with one mark. The
  receipt number lives in the link, not on the face.
- NEVER hide which model a Pilot runs on. It is in Details, one press away.

### 9. A run is one line
- MUST show a run as one working line: a chevron, then words. While the run is live the words
  shimmer ("Running the tests"). When it ends the line says how long it took ("Worked for 6 min").
- MUST open the steps only when the person presses the chevron, except a coding thread's live run (below). Steps are
  a plain list: an icon, a few words, a result on the right. The last step is the receipt link.
- NEVER show a tool call as a pill, a chip or a box, and never stream raw tool output into a chat.
- MUST keep steps closed in a Pilot thread, a chat and a channel: the person should not have to
  watch a Pilot work. A coding thread's run stands open while it works and folds to its one line ("Worked for Xs")
  the moment it ends, on the kit's size motion, at once under reduced motion (Max, Nov 30: "while working i dont mind
  it to be open actually like t3code, and as soon as its done it has to close or minimze asap"). A run the person
  opened or closed by hand keeps that. Settings, Appearance, "Steps of a run" sets a finished run: Closed (the
  default), Open in code and Always open.
- MUST stream a coding run's thinking while it works, as T3 Code's work log (Max, Nov 30 10:15: "while it's working,
  you see thinking streams, you see commands being run... as soon as it's done, condensed, hidden behind the work
  thing"): a thought is a step row like the rest, the brain and then its words on that row in the steps' text, never
  a "Thinking" title over a paragraph (Max, Nov 30 11:38: "just show the brain for thinking and then the text
  there"). Live, it shows its newest words, three lines at most; said, it is one line cut with an ellipsis; either way
  its chevron opens it whole. The run's line names the stage: "Thinking for 6s" while a thought streams, "Working for
  6s" while a tool runs, and the new word streams in under the shimmer, letter by letter on the stream fade, never a
  snap ("not just snap change, but like stream shimmer change"); under reduced motion it swaps. Two or more tool steps in a row are one group row in T3 Code's words
  ("Ran 2 commands", "Ran 2 commands, used the web 2 times, and performed 1 other action"), a terminal glyph for
  commands alone and the tool for a mix, closed unless the run works in it; commands in mono, each one line with a
  chevron. Coding threads only: a Pilot's runs stay one closed line with no thinking ("I don't want to see this for
  Pilots").
- NEVER put a diff in the chat, not even a "3 files changed" line under a run (Max, Nov 30 10:05: "I don't think we
  need any diff in the chat at all"). A coding thread's +/- is its panel's: the run card's repository row and Details'
  branch row carry it, and one press opens the Changes pane.
- MUST stop the shimmer when the system asks for less motion.

### 10. Five kinds of thread, one sidebar
- MUST make the kind visible in two places: the icon at the start of the sidebar row, and the
  icon or face in the top-bar pill.

| Kind | Icon | It looks like | A run shows as | The model lives |
|---|---|---|---|---|
| Pilot | the Pilot's face | Chat bubbles, both ways. You and one Pilot | One line, closed | In the box's tail and in Details, one pick (Nov 27 2026) |
| Chat | `chat` | The same bubbles, with whoever you call in | One line, closed | In each Pilot's Details |
| Code, here | `laptop` | Chat on the left, changes on the right | Open while it works, its thinking streaming; one line once done, the chevron opens the steps, commands in mono | In the box's tail, before send |
| Code, cloud | `cloud` | The same screen, running on a cloud computer | Open while it works, its thinking streaming; one line once done, the chevron opens the steps, commands in mono | In the box's tail, before send |
| Channel | `hashtag` | Rows, not bubbles; replies open in a side thread | One line under the Pilot's message | In each Pilot's Details |

- A Pilot thread is a conversation, never a code view. MUST answer in grey bubbles on the left,
  one bubble per thought, with the run closed to one line above them. The person's bubble is on
  the right. The thread is anchored to the bottom, like any chat.
- NEVER show a diff, a terminal or open steps in a Pilot thread or a chat. Those belong to a
  coding thread.
- While a Pilot works in its own thread, its face (24) MUST lead the working line and move. When
  the run ends the face leaves and the line says how long it took. The bubbles stay faceless: the
  top-bar pill already says who this is.

- MUST offer the kinds from one New menu: Chat, Code on this computer, Code in the cloud, Channel,
  Hire a Pilot.
- MUST call with @: a card lists Pilots, people and models. Choosing a model starts a coding
  thread on that model.
- MUST turn the chosen name into a mention chip in the composer at once: a grey pill, 24 high,
  with the real face of the Pilot or the person (16) and the name in 600. The sent message keeps
  the chip. NEVER leave a mention as plain @text.
- NEVER put a Pilot picker or a model picker in the composer of a chat or a channel.
- NEVER put a setting inside any composer other than the model (Max, Nov 27 2026: "the model picker inside the chat
  box"). A coding thread's and a Pilot chat's model is the box's tail, before send: its name and effort as quiet words
  and a chevron, no logo (walk r5, owner Nov 29; walk r4 had led it with the provider's logo). Nothing hangs under the box; where the thread runs and how full it is live in Details.
- MUST use one sidebar for a solo builder and for a team. Order: Pilots, channels, threads, people.
  A solo builder can add a channel or a person at any time and nothing moves.
- MUST draw a Pilot row as Reason draws one (owner, Nov 27 2026): 56 high, a face 32 on the lead edge, the name and
  its last line on the text edge. Every sidebar row's words start on one of two edges: the lead edge (section names,
  thread titles, Show more) or the text edge (nav labels, Pilot names, channel names).
- MUST draw a coding thread as a two-line row as well, 56 high, with no leading tile: the title on the lead edge,
  then a meta line of small glyphs in this order: where it runs, the PR and its state, the changes. Nothing sits on
  the meta line without data behind it. A chat stays one line, 32 high.
- MUST show five rows in a section, then "Show more". Each person can set 3, 5, 10 or all in
  Settings, Appearance, "Rows per section".
- MUST have one sidebar button. It lives at the top of the sidebar and moves to the top bar only
  while the sidebar is closed. NEVER show it in both places.
- MUST keep threads in one flat list, newest first. NEVER group them under Today or Yesterday.
- NEVER add a "Needs you" section. A row that waits for you carries the signal dot where it is.
- MUST keep a row that is unread or waits for you visible when its section is folded.
- MUST centre a Pilot chat's name in the top bar, in a pill. Pressing it opens Details on the
  right, closed by default: for a Pilot that is model, autonomy, computer and routines.
  A channel's and a thread's title sits at the top left, discreet, as a coding session's does (owner, Nov 28 2026):
  a channel reads "#name" with no glyph, a chat leads with its bubble and a coding thread with its laptop. Pressing it
  opens Details too.
- In Details, pressing the Pilot's name renames it (the name is plain title text that edits on click) and
  pressing its face changes its look. NEVER add separate "Rename" or "Change its look" buttons.
- A routine is a two-line row: its name, then when it runs ("Every night at 02:00"), with a toggle
  on the right. "New routine" sits under the list.
- In a channel, replies open in a side thread pane. A dropped file is a chip; hovering shows a
  preview card, and "Open beside" puts the file in the right pane next to the chat.
- MUST address an approval to the person who owns the work. In a team the card names them in its
  title and says who can approve at the right of its header.
- MUST give an approval full-length buttons: Approve and Decline, 32 high and 140 wide at least, stretched to fill the card's row (review 14, Nov 24 2026).
  A third action ("Always allow", "Read the email") is a grey pill between them, so Decline ends the row (owner, Nov 26 2026). NEVER a bare text link.
- NEVER make a separate enterprise look.

### 11. Mission Control is a board of tickets
- MUST show work as tickets on five stations: Plan, Build, Checks, Review, Shipped.
- MUST show on a ticket: its title, the Pilot on it with one or two words of state, and at most
  one mark. A live state shimmers.
- NEVER put a status dot on a ticket. A ticket that waits for you carries the "Needs your OK" mark
  with its `alert-circle`; one that waits for someone else says so in a plain mark ("Waits for Sam").
- MUST draw a shipped ticket as a quiet row without a card: title, face, Pilot and time.
- MUST use the `mission-control` icon (a board) in the sidebar and the top bar.
- A failed check sends a ticket back to Build. A second failure brings it to a person, in Review,
  with a "Needs your OK" mark.
- MUST divide stations with one hairline. NEVER box a station.
- MAY show four numbers above the board: on the board, needs you, runs today, spent today.

### 12. The sky
- MUST use the plates in `backgrounds/`: `sky-day.jpg` in light, `sky-night.jpg` in dark. It is a
  soft blend of sky and a peach haze in one slow swirl, with fine streaks along the flow.
- MUST keep it to covers, landing pages, sign-in, empty states and behind a product shot.
- MUST set only headlines on it: ink on day, paper on night.
- NEVER use it inside the product, inside a card or on a Pilot. NEVER draw brush marks.
- To render another size or seed, run `backgrounds/blend.js`.
- The landing page has no prescribed layout. Fixed: the logo files, the three typefaces, Pilots
  drawn by the engine, the voice. Open: layout, how much sky, scale, motion, Pilot colours.

### 13. Voice: plain, warm, accountable
- MUST write one sentence a new hire would understand. No jargon and no ids.
- MUST say what was done, what was skipped and where the receipt is.
- MUST keep the same fact wherever it is reported and change only length and detail: a thread says
  what happened and gives the proof, a channel adds who and when, a digest gives counts and what
  needs you, a report gives outcome, money and risk.
- NEVER use exclamation marks, and never joke while something is broken.
- Correct: "Done. 14 tests passed. I skipped the phone check." Wrong: "Successfully completed all
  tasks."

### 14. Icons: use them, never decorate with them
- MUST take icons from Hugeicons (stroke rounded), ported by `tools/icons/hugeicons/map.txt`: stroke 1.25
  (owner, Nov 16 2026: Reason's finer lines), at 12, 14, 16, 18, 20 or 24 px, in the colour of the text beside
  them. 12 and 14 are the small cuts, each its own port; a 12 px icon draws at stroke 1 (owner, Nov 23 2026: this
  replaced "24 grid, stroke 1.5, at 16 to 24"). The guard `brand_icons` holds both.
- MUST draw the two icons of the chat box (`plus`, `arrow-up`; `stop` while a turn runs) at 18 with stroke
  1.5 (owner, Nov 24 2026: "icons could be bolder"). They are the only icons off the 1.25 stroke.
- MUST mark the default of a set (the default account, the default model) with `crown` (Hugeicons `CrownIcon`), 16,
  in the text colour. NEVER a radio, a filled check or the word "Default" for it.
- MUST use one icon where it helps scan a list: sidebar rows, the steps of a run, the composer,
  toolbars, device and Git rows.
- MUST draw "needs you" with one icon, `alert-circle`, in second text (owner, Nov 30 2026: the hand
  "just doesn't fit"): on an approval card before its title, on the mark that waits for a person,
  on a sub-thread's row and a card's state pill. It is the only icon on a card or a mark. A failed
  state wears `x-circle`, never `alert-circle`. The `hand` means a hand: Take over and Hand back.
- MUST draw the approval modes as Ask first `shield`, Auto `shield-check` and Full access `zap`, in the
  access menu, the people menu and a person's mode mark alike.
- NEVER put an icon on any other mark, a heading, or a button whose word is clear.
- NEVER use two icons for one idea, fill an icon, use two tones, or draw one by hand. If one is
  missing, take it from Hugeicons and add it to `map.txt`.
- MUST draw another company's mark (an agent, a model's maker, a connector) in its own shape,
  filled with our gradient and never with its brand colour: at 150 degrees, sky `#7cc4ff` at 8%
  to deep sky `#0b63bd` at 92% on light, sky to peach `#ffd9c4` on dark. It is the landing page's
  `--logo-fill`, and the app's `logos::fill`. Where only one colour can draw, use `#4393de` on
  light and the sky on dark.

### 15. Readable in both modes
- MUST design both modes. Dark is not light inverted: the grey lifts above the ground.
- MUST meet WCAG AA for every text pair in light and in dark. The computed ratios are in
  `tokens.json` under `colour.contrast`.
- The one exception is the owner's: section heads read as Reason's, under AA (relayed Nov 29 2026: "their type matches
  Reason's section name exactly"; Nov 30 2026, asked whether to raise them: "follow reason machines and go from
  there"). The head ink (`head_ink`) is the ink at 40% in light and 42% in dark, where our sidebar is darker than
  Reason's and 40% read a step fainter (3.5:1 against Reason's 3.7:1). It heads the sidebar, Search, @, every menu's
  groups and the Details pane: about 2.5:1 on the light sidebar and 3.8:1 on the dark one. Settings' section labels
  stay Reason's settings label, 12 in third text.
- MUST show focus as a 2 px ring, 2 px away: deep sky on light, sky on dark.
- MUST keep targets at 40 px or more, and hold Pilots still when the system asks for less motion.
- MUST follow the system mode unless the person chooses.
- NEVER say something by colour alone, and never by hover alone.

### 16. Components, in px
| Part | Measure |
|---|---|
| Button | Height 32, small 28 (review 14, Nov 24 2026: thinner and longer, like iMessage's box). Full pill. Padding 20, and 140 wide at least when it decides something. In a decision row (approvals, questions, any card that decides, the Home deck, the first-run foot, sheet foots) the buttons stretch to fill the row 8 apart: one takes the whole width; when one button is the primary, two split it 60/40 and three split it 60:40:40 primary-to-quiet; otherwise they split equally (`card::decision_row`, Nov 26 2026). Inter 500, 15. Two styles (Nov 24 2026): the primary is filled, ink on light and paper on dark, one per area at most; every other action is quiet, a grey pill. The 1 px outline is the quiet style's one exception: a row's single small action ("Sign in", "Sign in again"), never a second button in a bar. Nothing else draws a button: no hand-built box, no corners but the full pill, no hairline under 1 px, no colour fill (`tokens.json` `components.button.families`). An area is a pane or page header, a card, a sheet foot or a row; a header's actions are small buttons. |
| Mark | Height 30. Full pill. Padding 12. Grey fill. Inter 500, 13. Words only, no dot; `alert-circle` (16, second text) on the one that waits for you. Who and when in a tooltip. |
| Mention chip | In the composer: height 24, full pill, selected grey, face 16, then the name in 600. In a sent message: the name inline at the text's height, in the mention ink at 600, no pill and no face (Max's review 15, Nov 24 2026: the chip in the bubble was heavy). |
| Working line | Chevron 14, then 4, then Inter 500, 14 / 18, third text. Shimmer 2.4 s while live. |
| Steps | 13 / 18, second text. Icon 16. A 1 px rule on the left, 14 in. 6 between steps. |
| Chip | Height 30. Full pill. Outlined. For a link, a branch name or a list filter (`Segmented::filter`) only, never a tool call. |
| Field | Height 44. Corners 16. One hairline, no fill. Focus: 2 px deep sky. |
| Search | Height 34. Full pill. One hairline. |
| Composer | One row in a conversation, as Reason's (owner, Nov 29 12:50: "it's still too thick... Reason Machines and Grokbot were much thinner"): at rest and while the words fit, Height 46, the plus, the words, the tail and send on one centre line. When the words wrap past that row it grows into two layers (owner, Nov 29: "the Reason Machines kind of double-layered thicker chat box"): the words on top, 12 from the top and 12 in, then one row of the plus at the left and the tail and send at the right, a bar 56 high; one line makes it 93 in its hairline, and New's box stands so at rest, as Reason's home does. Coding threads and channels stand as the two layers at rest too; a direct chat (a Pilot's DM, a person's DM, a group chat) keeps the one row (owner, Nov 29 18:24: "I said I want to migrate to the Reason Machines one where it's double lined... for every type of messaging format... except for pilots and DMs"). It grows up as the words wrap, on a spring with a slight overshoot (owner, Nov 29: "it kind of bounces up a little bit"), at once under reduced motion; 200 high at most. While the reader is up the thread it folds at once to the one-line pill of the plus, the words and send (owner, Nov 29: "if you scroll up, the chat box actually minimizes"); focus, typing or the thread's end open it again. Corners 23: half a button and its inset, concentric with it, the row a full pill at the same 23. One hairline, no shadow. In dark it is the ground's own #121212 on a 1px #252525 edge, two steps under the composer's grey on the dark ramp (Max, Nov 30: "our gray chat box ... a couple shades darker"; it read #1f1f1f, #242424 before that), so it stands off the page by its edge as light's box does; in light it is white with a 1px #ebebeb edge. A shelf on the box (a notice, the goal and queue tray) takes the box's fill in dark and its #252525 edge over its top and sides; in light it keeps its grey and no edge. One kit definition (`nova_kit::controls::composer`) that every chat surface calls, centred on its column. Plus on the left, send on the right: round buttons 32, 7 in from the bottom and from each side (owner, Nov 29, on the Pilot box: "the circle should get bigger"; walk r5 had Reason's 28, walk r4 had 36). Icons 18 at stroke 1.5, the plus and the arrow one cut and one size. In the row the words start 8 after the plus; the placeholder is in second text. The tail stands before send by 4: the model and its effort as quiet words (14 / 420, the name in second text and the effort in third, 4 apart; DECISIONS, Nov 29 walk), a chevron 12, padding 8 each side, and no logo (owner, Nov 29: "neither of those do you see the logo. So the model picker should be more prominent, not the actual model inside of the chat box"); a press opens the one model menu, which keeps its logos and checks the effort shown; its tooltip names the model and the effort, so a narrow box that drops the effort still says it. A channel shows "2 working" there instead, led by a dot 6 in sky, only while sub-threads run; a press opens them. Past 75% full, one warning mark 14 (in a 24 hit, its figure in the tooltip, a press opens Details at Context) stands right of the tail. Nothing else: no mic (voice notes have no back end yet), no setting, no context ring, nothing under the box. Send is always a solid circle: the ink with a ground-colour arrow when there is something to send; with nothing to send, one quiet step off the box with a third-text arrow (owner, Nov 29: the faded ink disc's "colour on it's a little bit weird"). The plus is a bare glyph in second text, no ring, no fill at rest and the hover grey on hover. |
| Model menu | Four layers, as T3 Code's (Max: "provider favorites models reasoning levels and then to the bottom you can see you know Permission access modes"), above the box's model words. A rail 44 wide on the left: the Favourites star, a short rule, then each offered agent's logo 18 centred on a 32 square (the chosen one on the selected tint, its name in a tooltip), Settings at its foot in its own slot. It shows whole squares only, every one the room over Settings holds; where more agents are offered, the next one's top peeks out under a fade in the room under the last whole one, and the rail scrolls inside the menu. Beside it the list, 276 wide: search on top (36), then the rail's choice, rows 32, padding 6. An agent's list holds its current models; the models a newer one of their family replaces (by the registry's own names: Opus 4.8 under Opus 5.5) sit behind one quiet "Older models" row at its end, which a press opens in place. The Favourites star lists every starred model of the offered agents, each led by its agent's logo 16, in a steady order while the menu is open. A search spans every agent and every generation under the agents' headers. A row is its name, its key in third text (cmd-1 to cmd-9 on the first nine rows), the star on the row under the pointer, and a check on the chosen row. Under the list, one or two lines in second text: the highlighted model's own description from its CLI, less its name where it restates it, or nothing. Right of the list the reasoning column, 164 wide past a fading hairline: "Reasoning" and the highlighted model's name, then its own levels, Default on the recommended one, a check on the one in use; it follows the highlight, and a path from a row to it keeps its model (a safe triangle, the crossed row taking it after 300 ms at rest). A press on a level picks the model at it and closes. Where the window has no room for the column (narrower than the menu with it plus the margins), the menu is the rail and the list, 320, and the levels fold into a stepped slider under the list (Max's 04). Under it all a bar 44, pinned: the access button at its end, its level's icon 14 and word and a chevron 12; a Pilot's chooser has "Save as this Pilot's model" there instead and a menu with no agent added has Connect, either centred. The button opens the access popover upward from itself, its right edge on the button's, inside the menu (Max's 03): "Access", then the agent's own levels as a list, each row its icon 14 and name with its one line under it in third text, wrapping where it is long, a check on the lit one and "Default" on the agent's own default. An agent offers the levels its own CLI has (owner, Nov 29: "it has to route properly to that agent's actual permission systems"), each reaching the CLI as that CLI's own setting: Claude Code Full access (zap), Auto (shield-check), Accept edits (pencil, `--permission-mode acceptEdits`) and Plan (notepad, `--permission-mode plan`); Codex Full access (`never` + `danger-full-access`), Auto (`on-request` + `workspace-write`) and Read only (eye, `on-request` + `read-only`); Pi Full access alone, as it asks about no call; an ACP agent the three. Full access never passes a bypass switch: the hub answers every call the CLI asks about, so a Pilot's holds still stop. The level the agent's runs take is lit, Full access with no last choice, and a press keeps the menu and the popover open. A pick carries the access to the picked model's agent, or that agent's nearest level where it lacks it (a tie goes to the one that lets less run unasked); Ask, the floor a setting holds, is never moved. No speed choice: no agent's registry entry offers one yet. It opens beside the box, never on it: on the side of the box's dock (New's switch over it, its project row under it) with more room, its right edge on the model words', 8 off. It is 420 high where that side has the room and holds five model rows at least; where neither side of the dock has that, it stands over the dock's row on the roomier side of the box rather than shrink, and that row fades out while it is open. At the smallest window (720 by 480) it is as tall as the room, so it is whole in the window. Every column shows whole rows only and fades its fold where more are under; the list scrolls inside and the bar never leaves. Keys: Tab and Shift-Tab move rail, list, reasoning, bar; Up and Down move within; Enter picks; Escape closes the popover, then clears a search, then closes the menu; cmd-1 to cmd-9 pick; typing searches. A click on a model picks it and closes. The menu opens on the thread's model and level; New starts on the model and level picked last in New, else the lead Pilot's. It opens from the model words of New, a coding thread and a sub-thread; a channel's box has none (owner: "channels don't really have models"). The box's model words carry no access (owner: "I don't want to see that icon pop up in the chat box"). A Pilot's chat has no access button: it runs in the Pilot's. |
| Menu | Corners 12, padding 8. Rows 32 with corners 6, labels 14 (`menu::REASON` in the kit). The one soft shadow. |
| Toggle | 36 by 20, a 16 knob 2 in (46 by 28 until Nov 20 2026; the owner found it big beside a row). Ink when on, grey when off. |
| Segments | Choosing one of a few has two looks, and the kit call says which. To switch a view or pick one value (Small, Default, Large; Cloud, Your computer): `Segmented::view`, the track: a grey full pill 30 high, the chosen item a ground-colour pill 27 high inside it with one hairline, sliding to a new pick on `ease::SELECT`. To narrow a list (All, On, Off): `Segmented::filter`, a row of chips 6 apart, the chosen one outlined darker. Nothing else switches a view: no underline tab, no tinted pill. The old `Segmented::new`, `.tint()`, `.in_card()` and `underline_tabs` are deprecated and draw the track. |
| Top bar | 56 high, no rule under it. A Pilot chat's name in a 36 pill in the centre; a channel's or a thread's title at the left (Nov 28 2026); share and the pane toggle right. |
| Details pane | 380 wide, opens on the right, closed by default (300 wide, rows 44 and 56, until Nov 20 2026; the owner asked for it bigger and airier). Rows 48 high, grey, corners 16, content 16 in with 12 between face, words and control; a sub-agent or routine row is two lines, 60 high. Blocks 24 apart. The face is 56; the name is plain title text that edits on click, nothing under it. Model, autonomy and computer are one block of label and value. Opened by the header's panel icon on every chat surface (Nov 27 2026); after a Pilot's own blocks, and alone elsewhere, four quiet blocks, each only when it has something: Workspace (the computer, the folder with its full path in the tooltip, the branch with its +a -d, the pull request and its state), Working (running sub-threads with their time, a press opens one), Usage (each account's window and its % left on a thin quiet meter: a 4 high neutral track, the third-text fill, the warning tone only under a fifth left; never the provider colour of the Usage page), Context (the same meter, "124k / 200k", Compact context as a quiet word). A row's glyph sits in a slot the width of a face, so every row's words start on one edge. Under the width where the chat keeps 360 beside it, it covers the chat from the right. Beside a coding thread's code pane its toggle stands at the chat column's top right and the panel opens over the chat column, never over the code pane (Nov 27 2026). |
| Sidebar | 264 wide. The head holds the workspace, the sidebar button, Back and Forward. Nav rows under it, each a glyph and a label (New, Search, Home; Search opens search and never shows selected). Order: Pilots, channels, threads, people. |
| Chat row | 32 high, corners 10. Pad 10, icon 18, gap 10, Inter 420, 14 / 18. Dot 8, 12 from the right edge. |
| Pilot row | 56 high, corners 10. Face 32 at Default text, scaling with the text size and never taller than its row less 8; 6 in from the row's edge, the name 10 after it, 500, 14 / 18; last line 400, 12 / 16 under it. Every list that shows a Pilot (the sidebar, Home) wears this face (owner's walk, Nov 28 2026). |
| Coding thread row | 56 high, corners 10, no leading tile. Title on the lead edge (screen 17), 500, 14 / 18; under it the meta line 400, 12 / 16, third text: place glyph 12, PR or branch glyph and state, counts in Geist Mono. |
| Sidebar sections | Show the five most recent rows (3, 5, 10 or all, set per person), then "Show more" as plain text on the lead edge. Any section folds to one line and keeps its count. Unread and waiting rows stay out. |
| Sidebar states | Selected: a grey pill, never a coloured bar. Unread: 600 weight and an ink dot. Waits for you: a signal dot or count. |
| Your message | A grey bubble on the right, corners 18 with one 6 px corner. Padding 8 and 14. |
| People chat run | With people (a DM or a group): one sender's bubbles of a run 2 apart, joined by the 6 px corner on their side, 16 between turns; their face beside the run's last bubble, a group's sender named over its first. Why: the Instagram and X join, Max's DM reference (Nov 23 2026); at 8 the join did not read. |
| Pilot answer | With a Pilot or in a chat: a grey bubble on the left, corners 18 with one 6 px corner on its side, padding 8 and 14, 8 between bubbles. In a channel: a row with face and name, no bubble. In a coding thread: plain text, no bubble. |
| Approval card | Fill ink at 3.5% (white at 5.5% on dark), with the signal at 35% as its hairline (review 8 washed it in the signal; review 10, Nov 20 2026, brought the grey back and kept the blue hint), corners 20. `alert-circle` in second text, the ask in one sentence, then one row of pills 32 high: Approve, Always allow, Decline, in that order at 60:40:40; where no rule is kept it is Approve and Decline at 60/40 (owner, Nov 26 2026). After the decision it folds into one mark. The live card is 520 wide at most, like every pop-up decision card (owner, Nov 26 walk, 03.png); its pills stretch inside it. |
| Pop-up card | A decision or connect card is 520 wide at most. It keeps its place in the talk (owner, Nov 26 walk, 03.png and 04.png). A connect card is one row: the connector's logo or a plug, its name, one state line, then the filled Connect button. |
| Ask tray | A Pilot's open question, on the chat box of a Pilot chat and a coding thread only (owner, Nov 26 2026). Flush on the box's top edge and 24 in from each side; the box's fill and line, top corners 16, no line under it and no shadow. Head: 12 from the top, 16 in, the question in the name style, a "1/4" stepper in third text at the right when there are several. A long question wraps and the tray grows by its lines; never "...". Choices are option rows 36 high with a key badge "1" to "9" at the right; six show, the rest scroll. No buttons: the chat box answers. |
| Side thread | A pane on the right, 320 wide: the first message, a "2 replies" rule, the replies, its own composer. |
| File | A grey chip, 32 high, corners 12 (owner, Nov 25 2026: thinner, as long): icon, name, size. Hover shows a preview card with "Open beside". |
| Coding thread | Chat on the left; on the right a panel with tabs Changes, Files, Terminal, Preview. Diff in Geist Mono 13 / 20. |
| Side pane | Beside the chat, never over it. 360 at least, half the window at most, edge draggable. One thing at a time. Under 900 wide it covers the chat and shows a back arrow. A coding thread's pane (Changes, Files, Terminal) first opens at 40% of the page, at least 400 and never past half (Max, Nov 30 11:38: "it usually takes up almost like 60 of the page"); a drag is saved as its share for every thread and it opens there again ("if they want to keep it at 25 we keep opening it at 25"). Its tab row down to the open page alone is that page's icon (and count) in a tight chip, then the dots (Max, Nov 30 13:09: "show that one page in the icon and then you know three dots"). A run's line and rows end at the message text's measure. |
| Ticket | Grey card, corners 16, padding 14. Title 600, 14 / 18. Then face 20, Pilot and state. Then at most one mark. No dot. Shipped: a row without a card. |
| Settings row | Label 400, 15 / 24, text, and one line 400, 14 / 20, second text, on the left (owner, walk Nov 29 2026: "a little bit bigger"; Reason's 13 / 18 over 13 / 18 before that, 14 / 18 over 12 / 16 before Reason, and 600 until Nov 20 2026); a value such as a pairing number stays 12 / 16 in third text; 60 high in a group card; one control on the right; one hairline under it. Column 736 at most. |
| Provider row | 56 high, content 16 in. Logo 24 in the logo gradient, then 12. Line one: the name, Inter 600, 14 / 18, text; it never clips. Line two: one state in 400, 12 / 16, second text, then 8, then the version in Geist Mono 12 / 16, third text, which clips first and stops at the first hyphen or plus (the full string is in its tooltip). Right, 12 between: an Update small button only when there is one, then the toggle. |
| Account row | 48 high, content 16 in. A 16 slot: `crown` on the default, empty on the rest (a third-text crown on hover and focus; a press makes it the default). Then 12, then the account's name, Inter 500, 14 / 18, text. Right: one state, then 12, then `more-horizontal` 16. The state is the plan's name (Inter 600, 13 / 16) when signed in, or one small outlined button ("Sign in", "Sign in again") when not. |
| Available row | Under the section name "Available to add": 48 high, logo 24, the name in Inter 500, 14 / 18, second text, and a small grey Add button at the right. |
| Row action | The last row of a group: `plus` 16, then 10, then the words ("Add provider", "Add account") in Inter 500, 14 / 18, text. 48 high. Never in a grey that a section name uses. |
| Small button | Height 32. Full pill. Padding 12. Inter 600, 13 / 16. Grey; a 1 px outline only when it is the one thing to do in its row; filled only when it is its area's primary. |
| Select | The control for one choice out of many (a model, a default): a grey pill 32 high and 200 wide, padding 12, the value in Inter 500, 13 / 16, a chevron 14 at the right. It opens a menu. |
| Card | Fill grey, corners 12, padding 16, no hairline and no shadow. A group of rows is the other way round: one hairline, corners 12, no fill. Never both on one thing, the approval aside. |
| Choice tile | For picking one or several in a question: 56 high, corners 16, one hairline, content 16 in. Logo or icon 24, then 12, the name in Inter 600, 14 / 18, and one line 400, 12 / 16, third text. Picked: the fill turns to the selected grey, the hairline leaves and `check` 16 draws in at the right. 8 between tiles. |
| Device map | A group of rows (one hairline, corners 16, no fill) holding a 52 bar with the search, a 320 region and a 44 foot: the legend at the left, minus, plus and a small Fit at the right. This computer is a 160 by 44 full pill; each linked one is 208 by 56, corners 16, grey fill, no hairline: icon 16, the name in 500, 14 / 18, one line 400, 12 / 16, third text. Chosen: the selected grey and a 1 px signal hairline. Lines are 1.5 curves, Direct in ok, Relay in second text, Offline and Off dashed 4 / 4 in third text, the chosen one in signal; each carries a Mark-style pill (22 high, 13) with its word. Search dims what it does not name to 40%. Zoom 0.75 to 1.5 moves the boxes and never scales their words; fit stops at 1.15. Linked computers stand 424 right of it and 88 apart, which leaves 240 for the pills; a column under 658 (that room, 24 clear each side) shows the List. |
| Onboarding step | A Pilot chat in the 680 column: the question as a grey bubble on the left, the choices under it 12 below, the answer as your bubble on the right. The foot is 72 high: "Step 2 of 5" in meta type at the left, then Skip (a grey pill) and Continue (the filled button), both 32 high, 8 between, stretched to share the rest of the row. |
| Reading column | 680 at most, centred; a coding thread 800. |

### 17. The talk on the left, the thing on the right
- MUST open a page preview, a file, a diff, a side thread or Details beside the chat, in the right
  pane. NEVER over the chat, and never in a pop-up window.
- MUST show one thing in the pane at a time. Opening another replaces it.
- It opens from: "Open beside" on a file, a tab in a coding thread, a reply count, the name in the
  top bar.
- A coding thread's Preview tab shows the running page with a Desktop or Phone segment.
- Width: 360 at least, half the window at most; the edge between the two can be dragged. Under 900
  wide the pane covers the chat and shows a back arrow.

### 18. Settings are plain rows
- MUST open Settings as one sheet over the screen it was opened from (owner, Nov 19: "a pop-up focus mode"): a grey
  rail with "Back to app" and the list of pages, and the page beside it. The screen underneath stays.
- MUST lay the page out as one column of rows, 736 at most.
  Pages: General, Appearance, Notifications, Shortcuts; then for the workspace Pilots, Models,
  Routines, Usage, Billing, Members, Security.
- MUST build every setting as one row: its name and one plain line on the left, one control on the
  right (a toggle, a segment or a short field). One hairline between rows. Each section's rows sit in one hairline
  group under its label (owner, Nov 19: "section off settings"); no fill, and never a box inside it.
- MUST ask one thing at a time when something is made or changed (New Pilot, onboarding): one question, one
  control, Continue. Never a form of buttons.
- The first run is a conversation with Nova, like the hello page of the site (owner, Nov 24 2026; it replaced a
  settings wall headed "Import everything"). It opens on the sky plate with the greeting in Funnel Display and the
  first question, then becomes a Pilot chat that asks five things, in this order: which AI plans you pay for; sign
  in to each; which account goes first (asked only when there are two or more); where work happens (this computer,
  then choose a folder or clone a repo); the text size, which the chat follows as you press. Anything found on this
  computer arrives already picked and says so in its line. NEVER ask to import everything in one step.
- MUST let every step be skipped, and the whole setup with "Skip setup" at the top right. MUST keep every step
  reachable later: Settings, Models, Providers for plans, sign-in and the default; New's picks over the box for the
  computer and folder; Settings, Appearance for the text size; Settings, General, "Run setup again" for all of it.
- Providers and accounts (owner, Nov 24 2026): MUST give each kind of line its own rank. The name is text in 600;
  the state is second text; the version is mono in third text; the section name "Available to add" is the 12
  section name; "Add provider" is a row action in text. NEVER set two of them in one grey at one size.
- MUST say one sign-in state per account, from one value: signed in (the plan's name, or "Signed in" when the plan
  is not known), signed out, expired, or checking. NEVER two states in one row, and never an account called
  "Default": an account with no name of its own takes its provider's ("Claude account").
- MUST choose models from a Select, and update a provider from one Update button in its row, as on the agents
  page. While it runs the button's word shimmers ("Updating"); when it ends the version cross-fades and the
  button leaves. NEVER print a green sentence under a row ("Connected: Max"): the row's own state changes.
- NEVER list Gemini CLI. Antigravity is the Google entry, in providers, in the model menu and in usage.
- Usage shows: spent of the monthly limit, today, runs today, one ink bar; then a row per Pilot
  with its face, an ink bar, runs and cost in Geist Mono; then the limits (monthly limit, ask
  before a costly run, warn at a share of the month).
- Usage colours go by provider (owner, Nov 23 2026; this replaced "bars are ink on grey"): Claude
  tangerine, OpenAI grass, Google deep sky (Antigravity; older Gemini CLI use counts under it), Cursor ink,
  xAI gold (walk r6: Grok and Composer both read as grey), every other provider the third text; never T3's purple. In dark, Cursor takes the second text and
  the rest a step darker than the third, so no bar is near-white on the black. Models
  of one provider are lightness steps toward the ground. The chart names four series plus Other,
  and stacked segments keep a 1 px ground gap. A meter fills in its provider's colour and turns
  the bad red when under a fifth is left. NEVER the sky on a chart or meter: it is the signal.
- Appearance holds: mode, text size (Small, Default, Large), signal, rows per section (3, 5, 10, all),
  bigger Pilot rows, two-line coding threads, steps of a run, motion. "Keep unread in view" is shown as always on.

### 19. Every change moves, smoothly
Revised Nov 21 2026 (owner: "motion is key, smooth animations"). It was "four things move".
- Every state change moves on the kit's motion tokens (`nova_kit::motion::ease` and `spring`): pages
  and steps glide in (160 to 260 ms, soft), menus pop in and fade out (120 ms in, 80 ms out), sheets
  rise in and drop away (240 ms in, 160 ms out; docs/brand/MOTION.md),
  panels slide on the drawer curve (200 ms at most), a new message rises in on its spring, toasts rise
  and slide away, a selection glides to its row, toggles and segments slide, a theme switch cross-fades,
  a press gives, a success check draws in and an error shakes once.
- A working line shimmers while a run is live (2.4 s, linear). The call card rises 4 px and fades in
  when you type @. The chosen name becomes a mention chip with its face. Pilots blink and look around.
- NEVER move at rest: no loop repaints an idle screen except the shimmer and the Pilots' eyes.
- NEVER a raw duration or curve; only the tokens. Something new appears where it will live.
- Under reduced motion, or with Motion off in Settings, everything lands at once in the same end state.

### 20. Ours, not a copy
Added Nov 24 2026 (owner: "we stole the exact T3 code flow"). A reference in "Four surfaces" says how a surface
behaves: what is on it, in what order, what a press does. This file says how it looks. When the two pull apart on
looks, this file wins.
- MUST hold content in one of three things and no other: a grey card (fill, corners 20, no line), a group of rows
  (one hairline, corners 16, no fill) or a floating menu (the one soft shadow). NEVER a white card with a 1 px
  border and small corners, and never a border that appears on hover.
- MUST say a state in words at the row's own rank. The trouble colour may set the few words that name a fault
  ("Sign-in expired"). The done colour is for a diff line and a drawn check, never a sentence.
- MUST show a choice as it is made: a picked tile or row takes the selected grey and a `check`; the default of a set
  takes the `crown`. NEVER a radio dot, a filled tick circle or a coloured badge.
- MUST draw every other company's mark in the logo gradient (rule 14), on the page with no tile behind it. On a
  provider, an account, a model and a usage row it is the only colour.
- MUST put one line under a name only when it adds a fact the name does not hold. NEVER a grey line that restates
  its title, and never mono for anything but the record (rule 5).
- MUST give a row room: 48 for one line, 56 for two, 16 in. NEVER the 28 to 36 px dense rows of a developer tool
  outside a menu.
- SHOULD ask in Funnel Display once on a screen that asks (the first run, New Pilot) and nowhere else.
- Because: a person should know it is Nova from one row with the logo covered.

## The eight checks

1. White or black, with one grey. No cream, no tint.
2. Sky is a dot or a count in the sidebar and the digest. Never a fill, never on a mark.
3. Colour on screen is a Pilot or a person.
4. Type ranked by colour and weight before size.
5. Pills, soft corners, no shadows. Every gap on the scale.
6. An icon only where it helps you scan.
7. Every sign-off leaves a mark. Every run leaves a receipt.
8. It passes AA by day and by night.
