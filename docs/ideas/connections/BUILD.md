# Connections as a shop, for whoever builds it (84)

`final.html` beside this file is the drawing. Everything in it can be pressed. The bar on top sets how much there is, the
width, the look and the ribbon; "Slow" shows the movement ten times slower. `pictures/` holds its states, for laying beside
yours. File names below are at `naid/0.0.12`, commit `3674c4d7`. They were read, nothing was built. "Desk" is
`crates/nova-desk/src`, "window" is `window/src`.

## What was chosen

The owner, 31 December 2026, of four ways ("One table", "Yours, and more", "Who can use what", "From the work"):

> "yours and more might be okay ... I don't mind a pop-up page. I don't mind like a usage like page either. It's actually
> pretty clean. But the yours and more, well, the yours is already a good place to start. Kind of a connection shop almost."
> "It opens up pretty central. If it opens up central, it should open up like the usage page. For sure. One table and skills."

So:

1. **What you have at the left, what you could add beside it.**
2. **It opens as Usage does:** a tab of its own among the others, its page in the middle of the pane. No sheet over the
   window, no second row of tabs. In the study it still opened inside the session; in this drawing it no longer does.
3. **Skills are a table** (76), one press from the left.
4. "Sign in to all" stays a button in the page (40), signs have no box behind them (41, 75), a skill has no sign, and
   nothing is said twice.

## What it is

**Left, "yours"** (320 px, scrolls by itself)
- On top "Needs you": only what is broken or signed out, each with its reason and the one press that mends it. With two or
  more sign-ins that ran out there is one white button, "Sign in to all". Nothing needs you: the part is not there.
- "Skills" with their number, then Services, Agents, Computers, Browser. One line each: sign and name. At the end only what is
  unusual ("Away", "Claude Code" for what only that agent brings, "Never used"). What works says nothing.
- A press opens that one thing at the right, in the place of the shop. "Add" at the foot of the left part brings the shop back.

**Right, the shop**
- "What do you work with?" over one field that takes a name, a link or a command, with the ribbon behind it (87: services are
  "lines", one ribbon for the page).
- What lies on this computer already, as one line with one press ("14 skills lie on Harbor already", "Bring them over").
- The services one does not have, three in a row: sign, name, what it is for. No box around each. What one has is not offered.
- "Passwords and pages", then "Something else": skills from a folder, a mailbox, an agent, a computer, an extension from a file.
- One press on a service connects it, and the row says how far it is ("Press Allow"). It stays where it is and then has its
  tick; at the left it comes to the top of its kind with "Connected".

**One thing**, at the right: what it may do (Only read, Do what I press, Change things), its tools with "Reads" or "Changes
things", which agent sees it and if not why with the press that mends it, in which projects it works, and at the end Remove.

**Skills**: name, what it is for, what it adds to each session, last used. A head sorts. The box for choosing comes under the
pointer; several at once get one bar at the foot: "Works in", "Put away". What was put away comes back from the end of the
table.

**Narrow:** up to 860 px the left part is 290. From 480 down there is one half at a time with three words on top: Yours,
Skills, Add.

## What is there already

| | Where |
|---|---|
| A page that is a tab of its own and belongs to no session | `View::Usage`, Desk `places.rs`; opened in Desk `lib.rs` (`View::Usage => self.places.open(..)`), drawn from window `areas.rs`, lit at the foot in window `foot/mod.rs` |
| All rows, how each stands and the one thing to do about it | Desk `connected.rs`: `Row`, `Stands`, `Does`, `groups` |
| The list as it looks today, its rows and their second line | window `control/connected.rs`: `draw`, `plug_row`, `more` |
| The field that takes a name, a link or a command, and the services | window `control/connect.rs` (`typed`, `enter`, `connect`), Desk `services.rs` (`ALL`: key, name, what it is for) |
| "Sign in to all" | window `control/whole.rs`, `first/round.rs` |
| Skills: seen, switched, added from a link, taken away and brought back | window `control/skills.rs`, `crates/nova-model/src/skills.rs` |
| Extensions and password managers | window `pages/extensions.rs` |
| The ribbon | `naid/ribbon`; without it the page is complete too |

## What is missing

1. A `View::Connections` beside `View::Usage`. An older window does not know it: `#[serde(skip)]`, as `Trace`, and opened again
   by the window itself. The plug at the foot, Find, and every `connected::show` and `connected::to` lead there. The settings
   lose their list "Connections" and keep the word as a way to the page.
2. Of a skill Nova knows its name, what it is for and where it works. **Not** since when, last used, how many files and how many
   words it adds. Files and size can be read from its folder. "Last used" is counted from now on: older ones say "Not known",
   never "Never". A column that has nothing to say yet stays out.
3. Of a service: last used, and since when.
4. What an agent brings by itself, such as connectors of Claude Code. Nova has no list of it. Leave it out until it has.
5. On or off for one agent. Today it is for a project. Leave it out.

## In this order

1. The view and its tab with today's list in it. All ways that lead to Connections lead there. Nothing else changes.
2. The two halves: the left part from `groups`, one thing at the right from `more`.
3. The shop: the field, the services one does not have, and connecting from there.
4. Skills as a table, with choosing several.
5. The narrow windows, keys (up, down, Enter, Esc back, `/` into the field) and a screen reader.
6. The ribbon, once it is there.

Each piece can go out alone. After 1 it opens as the owner wants it.

## Measure

- It opens in one picture like Usage, also with 20 services and 300 skills: only the rows one sees are drawn.
- From the plug to two connected services: 3 presses. Putting away ten skills: 6 presses, today 22.
- The rows keep their places while the pointer is on the page (Desk `connected.rs` holds them already). What was mended leaves
  "Needs you" once the pointer has gone.
- Nothing is connected, signed in or removed without the person's press, and nothing here can be pressed by an agent.

## Not settled

- By touch there is no pointer over a row: choosing several needs a long press.
- "Each session: 37 words" is an estimate, and agents may differ. Say it only once it is counted.
- The browser Aside was named as a measure. Its public help (31 December 2026) has Settings, Capabilities with three lists:
  what is on this computer and password managers; skills; servers of tools, of which three are offered and all others are
  typed in. It does not invite as this page does. Two things are worth taking: it works in the sites one is signed in to
  without connecting anything, and it lists a password manager only when it is on this computer. So: a service whose site one
  is signed in to in Nova stands first in the shop, and so does a manager that is here already.
- People, projects, computers and skills in the drawing are made up. An extension brings its own sign with it, so the drawing
  shows the general one for all of them.
