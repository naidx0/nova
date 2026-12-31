# The first start and the settings, for whoever builds them

`final.html` beside this file is the drawing. Everything in it can be pressed; the bar on top sets state, step, width, system, look and size of letters. `pictures/` holds fifty of its states, for laying beside yours; the bar shows all others. File names below are at `origin/naid/0.0.11-yes`, commit `3bcce8e7`. They were read, nothing was built. "Desk" is `crates/nova-desk/src`, "window" is `window/src`.

## What it is

1. **The first start** takes the whole window and asks one thing at a time. Each answer has a number that can be seen and pressed. The white number is what Enter takes. The last question is the first piece of work.
2. **The settings** begin with cards. One is wide and has the ribbon: it is the next press. Each other card is one thing and says how it stands on each computer, with a button where something is missing.
3. What was left open in 1 stands in 2, the question of the first work too.

It replaces: the changing middle of an ordinary new tab (`first::minute`, `first::draw`, window `first/mod.rs:890`, `:991`), the line "Set up this computer" with its cross (`pages/brings.rs:245`), and the four pages of the settings (`control/mod.rs:102`).

### Counted, by pressing it in a real browser

| | Presses | Seconds |
|---|---|---|
| Today, to the first finished work | 3 and 40 keys | 85 |
| Today, with bookmarks and sites | 7 and 40 keys | 107 |
| The earlier drawing "One at a time" | 7 | 82 |
| The same with bookmarks | 8 | 87 |
| **This one, with or without bookmarks** | **6** (Windows 5) | **86** (Windows 82) |
| **This one, a plan is signed in already** | **4** | **63** |
| **This one, second computer, everything brought** | **6** | **82** |
| This one, all three permissions given | 11, 4 of them outside of Nova | 102 |
| This one, left with Esc and done in the settings | 7 | 107 |
| T3 Code / Tern | 6 / 8 and 40 keys | 135 / 227 |

Seconds are calculated, nobody was timed: 1.35 to find, 1.1 to point, 0.2 to press, 0.28 a key, 4 words a second, 27 for the download, 8 for the sign-in, 30 for the work. So 65 of 86 are waiting. The one press at the maker's page is counted in ours and not in the last line. OMP loads 400 MB and takes longer than 27 s.

## The first start, step by step

**Which questions come** is settled once, when it begins, from what is known. What is known is not asked:

| Question | Left out when |
|---|---|
| What the other computer has | none has joined, or it was brought |
| Plan and sign-in | an agent can answer (`Desk::nobody` is false, Desk `first.rs:353`) |
| Bookmarks and sites | already brought, or `nova_pages::others` finds no browser |
| Another computer | one has joined |
| What this Mac allows | Windows, or all is allowed |
| First piece of work | never |

READY is what exists, NEEDS is what is missing.

### 1. Which plan do you have?
- Answers: 1 Claude, 2 ChatGPT, 3 Google AI, 4 SuperGrok, 5 Devin, 6 None yet ("A free model, 400 MB"), and below, quieter, 7 "Nova is on my other computer".
- No answer is lit: Nova cannot know it. A press begins the download **and shows the next question at once**. The download goes on below it.
- READY: the six and their order `first_six` Desk `known.rs:109`; signs `marks::agent` window `marks.rs:157`; download and sign-in in one press `bring` window `first/mod.rs:500`.
- "None yet" is OMP with Stencil, the last line of `USES` Desk `known.rs:148`. Choose it directly, do not ask "What should OMP use?". Its sign-in page has to show the sentence of that line: "Stencil may train on what you send, until you turn that off in your account". OMP with other plans stays under Settings, Agents.
- NEEDS: a look for "still asking" (`waits_for_agents` Desk `models.rs:635`): on the very first start the engine takes up to 10 s to know who is signed in. Show the question at once; if an answer arrives before a press, go on by yourself and show the agent with a tick below. After a press do not change the question any more.
- NEEDS: Antigravity and Devin say who is signed in only in a talk (`known.rs:213`). Until that is mended they are asked.

### 2. The sign-in
- Not a step of its own. When the download is done and a question is open, **that question stays until it is answered**; meanwhile the line below it says "Claude Code" with "Sign in", for who wants it at once. After the answer, of whatever kind, the sign-in opens by itself, and then comes the next question. At the first work it opens over the work, which waits for it. Nothing ever takes away a question that somebody reads.
- The same holds for a failure: it stands in the line below, and becomes the question after the answer.
- After Esc nothing opens by itself: the sign-in stands over the box and in the settings.
- "Sign in to Claude in your browser". 1 "Open it again" (lit), 2 "Another plan", 3 "Go on meanwhile".
- READY: it begins by itself `goes_on` window `first/mod.rs:641`; its end is seen by looking every 4 s and when the window comes to the front, `looks_again` `:805`, `back` `:746`.
- "Go on meanwhile" puts one line below the questions: sign, name, "Sign in".

**When it goes wrong** the heading is the reason, in the words of `Fails::says` (Desk `first.rs:191`), and nothing else explains it:

| What happened | Heading | 1, lit | 2 | 3 |
|---|---|---|---|---|
| No net | You are offline. Below: "It goes on by itself once you are online" | Try again | Another plan | Go on meanwhile |
| No plan in this account | This account has no plan for it | Another account | Another plan | Go on meanwhile |
| Stopped in the browser | The sign-in was stopped | Sign in again | Another plan | Go on meanwhile |
| All other reasons of `Fails` | its sentence | Try again | Another plan | Go on meanwhile |

- READY: trying again is the same `bring`; another account `first::change::asks` window `first/change.rs:158`.
- NEEDS: begin again by itself when the net is back. A sign-in that somebody closes in the browser never fails today: after 15 minutes Nova stops looking without a word. After 3 minutes the page should say "The sign-in did not finish" (that sentence is there).
- NEEDS: another plan while one is downloading. Today `Minute.brings` holds one; `another` `:567` leaves the first one running without a way back. Let it end by itself and ignore it.
- The net goes away in the middle of a question: the question stays, only the line below changes to "You are offline" with "Try again". Bookmarks, permissions and the choice of the first work need no net. The work then waits: "Goes when Claude Code is ready" (`waits_for` `:733`).

### 3. Bring your bookmarks and sites?
- 1 "From both" (lit), 2 "Only Chrome", 3 "Only Edge", 4 "Not now". With one browser: 1 "From Chrome", 2 "Not now". With three: "From all", then each.
- One press reads, keeps and goes on. Below: "Bookmarks come over", then "226 bookmarks" and a tick. No count before the press, because nothing is read unasked.
- READY: `others` `crates/nova-pages/src/others.rs:118` (Mac: Chrome, Arc, Edge, Brave; Windows: Chrome, Edge, Brave), `takes_all` window `pages/set_up.rs:290`. Today the first press counts and the second brings; here one does both.
- Safari and Firefox are not among them, only by a file. Who has only those does not see this question; the file stays in Settings, Browser.
- Passwords are not asked here: they need four presses in Chrome. They are a card in the settings.
- **The signs.** `sign_of` `pages/set_up.rs:206` reads the sign out of the program at 48 dots. On a Mac the one of Chrome is a white tile with a small round logo, which is what looked bad. Read it at 256 dots and cut out the circle: middle at 0.5 and 0.498 of the side, half width 0.346. Then make it 48. For all others cut the empty edge off, so that they are equally large. Edge has no tile. Arc and Brave were not on this Mac: measure them. If a cut has white at its rim, take the whole sign. No file with these signs belongs in the repository; `public/final.html` has a plain globe instead.

### 4. Do you have another computer?
- 1 "Yes, add it" (lit), 2 "Only this one".
- After 1: "Open Nova there, press 7 and type" and six digits, large. 1 "Go on meanwhile", "The code lasts ten minutes". When it is typed there, the page goes on by itself and below stands the computer with a tick.
- READY: `devices::offer` window `devices/mod.rs:235`, good for ten minutes or three attempts (`crates/nova-road/src/native.rs:135`).
- NEEDS: the six digits alone. Today one needs a **link and** six digits (`connect` `:367`). Two computers on the same network could find each other and need only the digits; everywhere else the link stays. **Until that is built the page shows "Copy the link" and the digits**, and the other one "Paste the link and all six digits", as today.
- Today the other computer is asked "Let X use this computer?" (`both` `:421`). That stays; it appears there, over what is open.

### 5. On the second computer
- After 7 at the first question: "Type the code from the other computer", six boxes, "Paste a link instead". Digits are typed, Backspace takes one away, the sixth goes on by itself.
- Then "Bring this from Office PC?": settings and look, 6 plugins and 14 skills, 187 passwords, all ticked. 1 to 3 switch a tick, the white button "Bring over everything" or "Bring over 2 things" is Enter, 4 is "Not now". The other computer asks once "Give these to MacBook?".
- Then the sign-in of the same agent opens: a sign-in is never carried over (invariant: a plan is used only by its maker's program).
- If it does not answer: "Office PC does not answer", "Settings show what it has once it is back", 1 "Go on" (lit), 2 "Look again". **Never "asleep"**: asleep, off and no net look the same to Nova (`Reach::Away`, Desk `lib.rs:295`), and nobody shall be told that a computer sleeps when it does not.
- READY: what the other one has: agents `agents_at` Desk `health.rs:107`, plugins `works::plugins` `works.rs:377`.
- NEEDS: bringing itself. **Nothing copies plugins, skills, settings or passwords today**; `works.rs` only compares. It is planned elsewhere ("Bring over"). Until it is there, leave this question out.

### 6. What may Nova do on this Mac?
- 1 "See the screen", 2 "Press for me", 3 "Listen", 4 "Not now", which reads "Go on" once one was given. The first one that is missing is lit. All given: it goes on by itself.
- After "See the screen": a tick and "From the next start of Nova", because the Mac wants that. Do not start Nova again in the middle of the first start.
- READY: state `allowed` `crates/nova-windows/src/mac/rights.rs:63`, asking `rights::asks` window `over/rights.rs:118`.
- NEEDS: `rights::turn` `:284` looks each second only while the page of the Mac is open. It has to look here too. `again` `:265` has to come back to where one was.
- **A rule turns round.** The test `one_page_leads_to_what_a_mac_has_to_allow_and_nobody_meets_it_unasked` (window `over/tests.rs:537`) says that nobody meets this list at the beginning. The owner said "The onboarding should take me through setting permissions", which stands above it. Rewrite the test: the question comes once, one press leaves it, and looking alone asks the Mac for nothing.

### 7. What shall it do first?
- Four ideas with a picture of what one gets, then a box for own words. 1 "Find out where to see the northern lights" (Research), 2 "Make a page with a tea timer" (A page), 3 "Plan three dinners and the shopping list" (A plan), 4 "Say what lies in Downloads" (Your files). None is lit.
- Any letter begins to write in the box. A number in the box is a number, not an answer.
- The words of the idea are what is sent, nothing hidden. The picture is a drawing of the kind of result and belongs to Nova: four small pictures, 240 by 104.
- READY: `talk::send` window `talk/compose.rs:772`; waiting for the agent `first::holds` `first/mod.rs:724`.
- NEEDS: the four ideas (nothing like it is there). Try each once with all six agents before it ships. An idea that one of them cannot do is not shown for that one.
- 4 reads a folder: on a Mac the system asks for Downloads. That question belongs to the Mac.

### Small screens and large letters
- 1280 by 800, 1024 by 700 and 480 by 640: Back, the steps, Later, the gear and Send are always on the screen; only what is between them rolls.
- While something downloads the words shine ("Claude Code comes"), without a number: how long it takes is not known, and a number that only counts up was read as time that is left.
- Letters at 200 in 480: the box shows the sign of the model without its name.

### Leaving
- Esc or "Later" at any moment, also from the code and the sign-in. What runs goes on. The page shrinks into the gear, so one sees where it went. The gear has a ring. Then a new tab with the box, and the four ideas as lines below it, until a first work was begun.
- NEEDS: one kept value, for example `first-start`: `asks` with the step, `left`, `done`. With `nova.keep`. Do not use `brought-over` (`pages/brings.rs:34`), that is only about browsers. After a restart in the middle it goes on at the first question that is still open.
- Who has worked with Nova before (`Desk::is_new` `first.rs:474` is false) never sees it by itself. Settings, This Nova, "Set up again" begins it.

### Keys
| Key | Does |
|---|---|
| 1 to 9 | that answer |
| Enter | the lit answer, or what has the focus |
| Left arrow, Backspace | back |
| Up, down, Tab | through the answers |
| Esc | leaves. While a sign-in is open it only closes that |
| a letter, at the last question | writes in the box |

- NEEDS: a handler of its own in `keys::listen` window `keys.rs:40`, **before** `:134`, which puts digits into the box. The box must not have the focus at the last question. Cmd or Ctrl with a digit stays with the tabs (`control/mod.rs:908`).

## The settings

**Left:** search, "Set up" with how many are open, then 11 pages. A blue dot is "needs you", a grey ring is "not set up". The same mark is at the gear (window `foot/mod.rs:373`).

**The cards.** First the wide one: the first open thing in this order: what the other computer has, agent, bookmarks, other computer, permissions, services, passwords, phone, first work. It has one white button and "Not now", which takes it out of the count and leaves its card. Then a card for each other thing: sign, name, and

- one computer: a tick, or the button that mends it;
- two or more: a line for each, "MacBook" and "Office PC", with a tick, the button, "Not needed" (permissions on Windows) or "Once it is back" (that computer does not answer).

A press on the card makes it the wide one if something is missing, else opens its page. A press on its button does it at once. With all done the heading is "All set" and there is no wide one.

| Card | How it stands | What the button does |
|---|---|---|
| Agent | `agents_at` Desk `health.rs:107` | `bring` window `first/mod.rs:500` |
| Bookmarks and sites | mark `brought-over` | `takes_all` `pages/set_up.rs:290` |
| Passwords | NEEDS a count and a kept yes | `asks` `pages/set_up.rs:302` |
| Plugins and skills | `works::plugins` `works.rs:377` | NEEDS bringing |
| Services | `Desk::fills` `services.rs:195` | `connect` window `control/connect.rs:690`; several in a row NEEDS a queue, `round::all` `first/round.rs:88` does nothing with one computer |
| What it allows | `allowed`, only of this computer. NEEDS it from the other one | `rights::asks` |
| Computers, Phone | Desk `connected.rs:313` | `devices::offer`. The phone only in a build with `NOVA_PHONE_PAGE` |
| First piece of work | NEEDS `first-start` | the four ideas |

What Nova does not know about the other computer is a line without a tick and without a button, never a tick.

**The pages** and what goes there from today's four. Nothing is dropped:

| Page | From today |
|---|---|
| Agents | Connections: agents. "Keep agents up to date", "A new session begins with" |
| Browser | bookmarks, passwords, a file, "Agents use your sign-ins", "browsing history", "Bookmarks under the address", "Pages agents work in", "Agents open things", "Agents use", "Search the web with" |
| Services | Connections: services, meetings, extensions |
| Computers | Connections: computers, and what the other one has |
| Phone | Connections: phone |
| What this Mac allows | This Mac. On Windows not there |
| What agents may do | the same in General |
| Look | size, theme, lines, slim list, names, tabs and sessions that settle, "While you write", the two lines at the box and at the bottom |
| Notifications | the two lines, and the number on the app icon |
| Keys | Keys |
| This Nova | version, "Work is kept on", "Set up again" |

The drawing shows fewer lines on Browser, Look and Services than there are. Take all from `Desk::settings` Desk `settings.rs:169`.

- READY: what search looks through, Desk `does.rs:195`. Opening a page `control::open` window `control/mod.rs:1264`.
- NEEDS: a search field in the sheet, a way back when narrow, a page for each of the 11 in `SETTINGS` `:102`.
- Gmail is an address and an app password, not a page in the browser. Slack only in a build that has its key. So "Sign in to all" takes what works by the browser: Linear, Notion, GitHub.

## Measures

Every name is in window `tokens.css`. A test forbids sizes and times of one's own in a sheet.

| What | Measure | Token |
|---|---|---|
| Question | 35/42, 500; under 700 wide 25/32 | `--aloud`, `--hello` |
| Line under it | 14.5/22 | `--talk`, `--words2` |
| Column of answers | 520 wide; ideas 760 | new, none fits |
| Answer | 60 high, radius 16, 8 between them, 16 at the sides | `--r-pane`, ground `--raised` at 86 % over the ribbon, under the pointer `--chosen` |
| Words of an answer | 14.5/18, 500 | `--row-name`; second line `--second`, `--words3` |
| Number | 22 square, radius 7 | `--ctl-r-sm`, `--second`, ground `--under`, lit: `--words` with `--on-white` |
| Plan | 3 beside each other, 112 high, sign 28; under 700 wide 2 beside each other | `--name` |
| Idea | 2 beside each other, picture 112 high (84 when narrow), 12 between them | `--r-pane`, `--row-name` |
| Six boxes | 56 by 68, radius 16, 10 between, 24 in the middle | `--aloud`; the one that is next has a rim of 1.5 in `--words` |
| Steps | dots of 6, the present one 22 by 6, 6 between | `--to-come`, `--words3`, `--words` |
| Ribbon behind a question | whole width, 320 high, from the very top, fades from 30 % to 92 % | laid over as light |
| The same under 700 wide | cut where the ribbon lies: sign-in at 92 % of the picture, first work at 78 %, the others in the middle; never pushed sideways | the edge of the picture would show |
| Settings | 976 by 728, list 236 | `--r-box` |
| Wide card | padding 18, ribbon 96 high in its upper edge | `--raised` with 8 % white, solid, `--r-pane`, heading `--finds` |
| Its sign | 40, floats over the ribbon, its middle at 73 % of the width and 48 from the top; not at 200 % in 480 | `--words`, the three shadows of the ribbon's `BUILD.md`, chapter 1 |
| Small card | at least 196 wide, as many beside each other as fit, 112 high, padding 14, 12 between them | missing: `--under`; done: `--fill-1`; under the pointer `--soft` |
| Its lines | 28 high, 12.5/16; buttons 26 high | `--second` |

Widths: 1440, 860 and 480 are drawn. Under 700 the settings take the whole window: cards first, then search and the list. With letters at 200 % in 480 everything is one column, the ribbon at half its strength, and the answers scroll while the steps stay.

**The ribbon.** One on each question and on the wide card, nowhere else. Members of `members.js` in the ribbon's own folder: first question `start`, sign-in and the agent's card `agents`, bookmarks `web`, computers and codes `computers`, permissions `looks`, first work `routines`, services `services`, passwords `passwords`, phone `letters`. Behind permissions it sits 9 % to the right and 16 % up, behind the first work 7 % and 26 %, so that it does not run into words. It stands still. Nova has nothing for it yet. How it is built stands in the ribbon's own `BUILD.md` (`docs/ideas/ribbon/`), with its numbers in Rust and its program for the graphics card. Two things differ from there on purpose: it fades from 30 % to 92 % instead of 46 % to 97 %, because the question begins at 260 and not below it, and the wide card has no bright rim, because its white button says the same. Without a ribbon the page is complete.

## What moves

Curve always `--lands`. With "less motion" (`pace::at_once` window `pace.rs:58`) nothing moves.

| What | How | Time |
|---|---|---|
| Next question | comes from 40 to the right and fades in; Back from the left | `--slides` 160 ms, also by key |
| An idea is chosen | its card goes to where the words stand in the talk | `--slides`, `glide::shapes` `glide.rs:327` |
| Leaving | the page shrinks into the gear | `--slides` |
| A small card becomes the wide one | opens from its place and its size, on a solid ground above the others; these go to their new place | `--slides`, `glide::shapes` and `glide::slide` `:405` |
| Settings and menus open | from where one pressed, 0.94 to 1 | `--comes` 90 ms, by key at once |
| A tick instead of "comes" or a button | in its place | `--turns` 180 ms |
| The finished work | comes 8 up and fades in | `--unrolls` 160 ms |

Nothing may move under the pointer: a question that goes on by itself (the download is done, the code was typed) waits while a button is held down. `--seen` 250 ms protects the button that comes under the pointer.

## In which order

Each piece can be joined alone and makes something better at once. Each begins with a test that fails; a page is drawn in a test with `Screen` (window `tests.rs:27`).

1. **Round signs of the browsers.** `sign_of`. Test: a white tile with a circle comes out as a circle without a white rim.
2. **Four ideas under the box** of a new tab as long as no work was begun. Lines only, sent with `talk::send`. Test: a press sends exactly these words, and waits when no agent is ready.
3. **Numbers on today's question** "Which plan do you have?", seen and pressed, Enter and Esc. Test: 2 takes the second, Cmd 2 does not.
4. **The next question while it downloads**: the first start takes the window, with plan, sign-in with its failures, and first work. Keeps `first-start`. Tests: closed in the middle it goes on; Esc loses nothing; no net and back.
5. **Bookmarks** as a question, one press instead of two.
6. **A mark at the gear and the page "Set up"** with the cards for one computer. Takes away "Set up this computer" with its cross.
7. **Permissions** as a question. Turns the named test round.
8. **Another computer** as a question, with the link as today.
9. **The lines for each computer** in the cards.
10. **The 11 pages, search and the way back.**
11. **The pictures of the ideas**, then **the ribbon**.
12. **Services one after the other** with one computer.
13. **Six digits without a link** on the same network.
14. **Bring this from Office PC?**, when bringing exists.

With 1 to 7 somebody new on a first computer has the whole way. 13 and 14 need new things in the engine and hold up nothing.

Tests of today that will change: in window `first/tests.rs` from `:64` to `:401`, `first/walk_tests.rs`, `pages/set_up_tests.rs:274`, `:396`, `:418`, `over/tests.rs:537`, `control/tests.rs:756`, `:1768`, `:1894`, `:3618`, `:3668`, `foot/tests.rs:1359`, `:1377`, `crates/nova-desk/tests/does.rs:92`. Listed by their names; not each was read.

## Decided in the drawing

- **The next question comes while the agent downloads**, and the sign-in comes after the answer that is being given. Principle 1, the work goes on. Lost: who walks away in the middle of a question finds the sign-in only when they are back. Somebody who did not know the page was thrown out of a question by it; that is why.
- **"None yet" is one press**, without the question what OMP should use. Principle 1, nobody is asked what can be found out. Lost: OMP with a plan of one's own takes the way through the settings.
- **Permissions are one press to leave.** Lost: some will never give them; the box says so when one is needed (`rights::line` window `over/rights.rs:247`).
- **Each thing is a card and each computer a line in it**, not a card for each computer. Principle 5, the same thing never twice. Lost: one does not see one computer as a whole.
- **No button "Wake it".** Nova cannot wake a computer.
- **The first work is the last card** in the settings, because the new tab shows the ideas already.

## The drawing itself

`final.html` needs nothing else. In it a dashed button ("It is typed") stands for what happens on another device, and the browser in front is the maker's page. "Paste a link instead" and "Show" lead nowhere there. Its source is not here, for it holds the signs of other makers' programs. Where Nova reads such a sign out of the program itself, the drawing has a plain globe.

## Before you begin

The owner chose one question at a time, the plan and its sign-in first, answers by number, the first piece of work last, Esc at any moment, and cards in the settings (85 and 86 in `docs/decided/`). One thing changed after that: somebody who did not know the page was thrown out of a question by the sign-in, so a question now stays until it is answered. The owner sees that in the morning. **Pieces 1, 2, 3, 5 and 6 do not hang on it. Wait with 4 until their word is there.**
