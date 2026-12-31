# Finished and half finished work that is not in Nova yet

The owner asked for each of these between 24 and 30 December 2026. Many are built in part or for the most part. None is in 0.0.10, and only the Library (piece 3) is in the base of today, where 0.0.11 is to go out without it. Take one and finish it. Nobody has to be asked first, except where it says so (piece 8). 0.0.11 takes in nothing new any more, so all of this is for a version after it.

The branches `naid/was-...` hold that work. Each is **one commit on `ba52d2a4`**. Nothing in them was built or tested after it was laid there. "Red" and "green" below are what was seen on the old state, before that. Sizes: small is hours, middle is a day, large is several days and begins with a study.

## The order, and why

| | Piece | Size | Why here |
|---|---|---|---|
| 1 | Sign-ins from Chrome | middle | Asked for five times, almost finished, one file with marks |
| 2 | Routines on signed-in pages | middle | Decided (14), built, and a routine is of little use without it |
| 3 | The Library as cards | small | Finished. It only has to come back after 0.0.11, together with the Memory page |
| 4 | Sessions from T3 Code and others | large | Engine and window are there, and all that is wrong is known |
| 5 | Both computers up to date | large | The engine half is there, and it is asked for with every version |
| 6 | OpenCode | middle | The rule is that all agents count, and this one cannot be installed from Nova |
| 7 | A running site of the other computer | large | Asked for three times. New work, on a road that is there |
| 8 | Several accounts | large | Asked for five times. The owner wants a study first (66) |
| 9 | Bookmarks on all computers | large | No secret in it, so it proves the road for everything that is to be the same everywhere |
| 10 | A true shared workspace | large | Decided (26), the largest of all. It needs a road that others are safe on |
| 11 | A repo beside the talk | large | Its first step is useful alone, the rest needs a drawing |
| 12 | Swarm | large | Engine and a first window are there, and it stands beside everything else |
| 13 | Pages close when the work is over | middle | Partly answered already by tabs that close after 12 hours (49) |
| 14 | Local models | large | Much code, and the last proof needs a real model on a real computer |
| 15 | Memory that tidies itself | large | It changes what a person said, so its long test has to be green first |
| 16 | Safari | middle | One browser on one system, never compiled |

The five small mends at the end fit in between.

## How to take a piece

1. Read `CLOUD.md`, then the newest `LEAD:` in issue 743. It names the newest base. On 31 December that is `naid/0.0.11-yes`, and it moves every hour. Look at the open issues and at `naid/*` too: somebody may have begun.
2. Make a branch of your own from the newest base. Never go on in a `naid/was-...` branch and never merge one.
3. See what is there: `git diff ba52d2a4 origin/naid/was-<name>`. Take over **only the part that belongs to the piece**. Some branches carry other work of those days. It is named below and stays out.
4. Where both sides had changed the same place, three texts stand between marks: first the base (`the-base`), then the state the old work began from, last the old work (`as-it-was`). The base wins. Put into it what the old work wanted.
5. No mark is ever committed. This finds nothing before you push: `git grep -nE '^(<{7}|[|]{7}|>{7}) '`. Try it once on the old branch, where it has to find some.
6. **Tests first.** Take the tests over alone and see them red for the right reason. Then the code. No test is made weaker.
7. The decisions of the owner win over this page and over the old code. They stand with numbers and pictures in `docs/decided/README.md` on `naid/owner-drawings`. The numbers from 28 on are those. The older ones used here are not in that file, so here they are:

| | Decided before |
|---|---|
| 4 | Nova adds no permission question of its own. Each agent runs in the mode of its own maker |
| 5 | Every movement follows the cards at the foot: things open from where they were pressed |
| 6 | Few words. Connecting is one popup: what, yes or no, done |
| 8 | Every feature is for all agents, never only for Claude Code |
| 12 | Nova never overloads a computer |
| 14 | Routines may use the pages the person is signed in to |
| 18 | Helpers are a plain list beside the talk. No tiles |
| 19 | The Inbox keeps its sidebar, with Memory and Library in it. A glass bar on top belongs only to a page one opens there |
| 26 | A shared session is a true shared workspace |
| 27 | Sessions, what is opened in them and sign-ins are the same on all computers of a person. For sign-ins that means passwords, never cookies. A copied link shows what one sees |

**For every look:** no coloured box behind a sign (33, 41, 75), no ring anywhere (50), no glass plate at the foot of the talk (52), real signs of programs (36, 89), few words (6), movement as in the cards of the foot (5). The settings and connections are being drawn anew (84, 86). So bring a new row there in the plainest form that the base has.

**A study** ends with a page in the issue: what is there with file and line, what you will do, the first test. Then you build. What only the lead can decide goes there as `STUCK:`.

---

## 1. Sign-ins from Chrome, on the same Mac

`naid/was-signins-from-chrome`, 24 files, 1 with marks. **Middle.**

**For a person:** one press, and they are signed in in Nova where they were signed in in Chrome. "Why can't I drag logins from my Chrome? That was such a lifesaver" (30 December). Decision 78: passwords with one press, and everything brought over at once.

**There:** the reader for Chrome, Arc, Edge and Brave (`crates/nova-pages/src/signins.rs`), the key from the keychain (`crates/nova-keys/src/theirs.rs`), the way into Nova's own engine (`mac/cookies.rs`), the popup with "Passwords too", choosing a person when Chrome has several, and Undo (`window/src/pages/sign_ins.rs`). 15 tests: a wrong key, a broken entry, a browser that goes on writing, a no, a locked keychain, what a killed Nova left behind. 2,000 made-up cookies were all there after a restart.
**Not there:** no picture was ever made, though the test for it is written (`pictures_of_sign_ins_from_another_browser`). No real Chrome and no press on the real question of macOS. "Sign in again at Google" is not said yet. Nobody read it. Its last runs were not seen to end.

**Rules**
- On a Mac only. Chrome on Windows ties its key to itself.
- This is the one exception to the sentence in `CLOUD.md` that Nova reads no keychain entry of another program. The owner asked for exactly this, between two browsers of **one** Mac. Between computers no cookie ever travels.
- Only on the person's press, one browser at a time, never at the start and never by itself. No agent can start it, ask for it or see that window.
- One question of Nova, then the one of macOS. A no is final for that press. Nova never asks for the password of the Mac.
- A value stands in no log, no error, no file and no message. The copy of Chrome's file goes at once, after a crash at the next start.
- Where the person is signed in in Nova already nothing changes. The popup says "Agents can use them too."
- Some sites tie a sign-in to the browser, Google first. Nova says so and does not pretend.
- It stays behind its switch in the settings, off, until the app is signed by Apple.
- The sentences in the code, the README and on the site that say what Nova reads change in the same commit.

**First step:** the one marked file (`crates/nova-keys/tests/keychain.rs`), then the tests of `nova-keys` and `nova-pages` on a Mac runner, then the pictures in light and dark, wide and narrow.
**Proven when:** made-up cookies survive a restart, all of them, one test site stays signed in, Undo takes all of it out again, and a search through logs and files finds no value (with one planted). The first real press is the owner's. Newer versions of macOS may shut other programs out of Chrome's folder: then it says so in one line.

## 2. Routines work in pages the person is signed in to

`naid/was-routines-signed-in`, 63 files, 14 with marks. **Middle.**

**For a person:** a routine reads the mailbox, looks into the shop or fills in a form, in pages where they are signed in. "Of course they can be signed. It's the whole benefit of the platform." (29 December, decision 14)

**There:** a run may `open`, `read` and `run` (`crates/nova-model/src/does.rs`: today `ALONE` forbids `open` and `run`). It knows which presses are harmless, also in lists and in seven languages (`crates/nova-pages/src/alone.rs`). Without a window it says "Open Nova, and it runs." and begins when there is one (`routines.rs`). A stop before every other press with a card "Once, Always on this site, No" (`presses.rs`). 20 tests.
**Not there:** the check on Windows was not green, and five tests of `nova-pages` were red there without a known cause. Nobody read it.

**Rules**
- **Do not bring the card before a press.** Nova adds no permission question of its own (4), and a question before an agent pays, sends or posts is ruled out for now.
- Our reading of that, until the owner says more: nobody sits there, so a run **leaves out** a press that is not known to be harmless, and says in its result what it left out. It never pays, sends or deletes in silence.
- Leave out what changes who may use sign-ins at all: `Untold` in `taste.rs`, the new default, the popup "Let agents use your sign-ins?", and the move of sign-ins between stores in `signs.rs`. That is another matter. A routine gets what the setting of today gives to agents, and "Never" stays Never.
- A routine in a session with guests gets no sign-ins of the owner.
- Routines stay in sight (82).

**First step:** the tests in `crates/nova-host/tests/routines.rs` and `crates/nova-pages/tests/pages/alone.rs`, changed to "left out and said" where they expect the card.
**Proven when:** a pretend routine opens a signed-in test site, reads and fills in, leaves out "Send" and names it. The same on Windows, twenty times. The five red ones there are asked on the base too.

## 3. The Library as cards

In the newest base already, from `naid/memory-and-library`. No `was` branch, and no marks. **Small.**

**For a person:** what the agents made stands there as cards with small pictures, with the filters on top. "Library should be like a left-to-right thing, like four elements". "No sidebar on the library please filters on top only, and make it drop downs" (29 December).

**There:** all of it, in `window/src/control/library.rs` and `window/src/control/tests/library.rs`, with about thirty tests: only the cards in sight are made, ten thousand scroll like a hundred, keys, menus, a computer that is away, a file that is gone, long names, newer things that wait while somebody is at the cards. On 31 December these files were the same in the newest base and on its branch, and the runs told in issue 731 were green in their second round.
**What is open:** row 17 of issue 743 lets 0.0.11 go out with Memory and the Library as in 0.0.10 (42, 82). The table for 0.0.12 names only Memory (43). Nobody decided against the cards, so they have to come back by name, or they get lost.

**Rules**
- The Memory page goes first (43), and whoever builds it knows of this.
- The Inbox keeps its own sidebar (19). The Library has none of its own.
- Nova's greys, letters in clear sizes (42), no coloured boxes (75), no ribbon behind buttons and menus (34).
- A card says on which computer its thing lies when that is another one.

**First step:** look whether row 17 has taken the cards out by now. If so, bring back the two files as they are at `e2f11ec0`, the tests first and red. If not, make sure that whoever does row 17 keeps them on a branch.
**Proven when:** the tests are green on Linux and Windows on the base after 0.0.11, the 95th percentile of scrolling is under 8 ms with 10,000 things, measured in one run beside 100, and there are pictures beside 0.0.10. The owner looks before it goes out.

## 4. Sessions brought over from T3 Code, Claude Code and Codex

`naid/was-bring-sessions`, 37 files, 9 with marks. **Large**, for what the first reading found.

**For a person:** one sheet lists the old sessions of other programs. Tick, "Bring", and they go on in Nova with all that their agent knew. "Tell agents to take session from like t3 code and import" (28 December).

**There:** the engine (`crates/nova-host/src/bring.rs`), the readers of the logs (`crates/nova-agents/src/transcript.rs`), the sheet with search (`window/src/left/bring.rs`), how it works (`docs/bring.md`). Claude Code and Codex go on, OMP and Grok Build can be read only, Antigravity and Devin cannot, and the sheet says so. 17 tests, green on Linux, Windows and Mac. The first list of 2,000 sessions took 1.3 s.

**The first reading stopped it with six findings.** Each gets a test that is red first:
1. **The tool of an agent looks through the person's old sessions before the person said yes.** The tool reads nothing. It opens the sheet with the agent's words in the search, the person chooses, and the agent hears what came.
2. **Claude Code answers with the id of the original, and Nova takes that for a copy.** After a restart the next message would go into the original. No new id, or the same one, is a failed copy, for every maker: nothing is sent.
3. **Old commands come over with their arguments, and with a key in them.** Only the program and its first plain word are kept, as "git commit".
4. **The log is another one than the one that was shown.** Folder, id and size are held against the list. Changed since: it is said, and the others still come.
5. **Of several that failed only the first is told when the sheet was closed.** The report stays until the person saw it.
6. **A copy that was deleted in Nova can never be brought again.** The next one gets a new id.

And five notes: pieces of one message are joined (Grok Build). A log is read before the store is locked, so that a line typed elsewhere waits under 50 ms while 300 sessions come. `thread/fork` of Codex gets `excludeTurns`, else a very long session does not start. The folder where the session ran counts, the project of T3 Code only when that one is gone. An invitation that nobody used and that is over is no sharing.

**Rules:** the original is never written to. Nothing is looked at before a press. Never a sign-in file. Of T3 Code only its list of sessions, opened to read. What comes is marked as words from outside. Nothing leaves the computer.
**First step:** finding 2, as it can harm somebody's work.
**Proven when:** the six tests were red and are green, the bytes of every original are the same before and after, and a second reading finds no stop. OMP that goes on is a later piece.

## 5. Both computers up to date from one place

`naid/was-update-both`, 37 files, 14 with marks. **Large.**

**For a person:** one press at one computer brings the others to the newest Nova too, and a row says when two versions do not fit. "Have a nice thing to update both" (29 December). They also asked that Nova notices when versions do not match.

**There:** the engine half. The word "bring yourself to the newest" and its answers (`crates/nova-model/src/newest.rs`), following it over the line (`nova-link/src/newest.rs`), doing it (`nova-host/src/newest.rs`), changing over with no window open and going back when the new one does not answer (`nova-setup/src/behind.rs`), and `beside`, the one function that says older, newer or same. 26 tests with made-up versions.
**Not there:** everything that a person sees. No button and no row calls it. A wish is not kept over a restart of Nova. An earlier head had reds: `who_asked_follows_it_through_the_change_to_the_new_one` on Linux and Windows, `a_late_finish_now_is_not_kept_for_the_next_update` on Windows, and six in `crates/nova-setup/tests/home.rs` on Linux. Run these first. Nobody read it.

**Rules**
- Nothing of a program crosses the line, only the word. The other computer gets the signed version itself, as it does today.
- Only a paired computer of the same person may say it. No guest, no phone page, no agent, no tool.
- Work is never cut off without "Finish now", which names what would stop. This computer goes last.
- A computer that is away gets it when it is back. Never "away" for one that is awake (68).
- A version is compared as numbers. One that cannot be read counts as older. What is missing is told by what an engine says it can do, never guessed from a number.
- All is well: nothing is said. A version behind that works is one quiet line in its row.

**First step:** those tests on the newest base, on Linux and Windows.
**Proven when:** every state has a test with two made-up computers, old on new and new on old, one that goes away at each step, and one that falls back. Then the button and the row, with pictures. The first real one goes from a version that knows the word to the next. Older ones say "Update it there once".

## 6. OpenCode, installed from Nova and in the list of models

`naid/was-opencode`, 37 files, 13 with marks. **Middle.**

**For a person:** OpenCode stands among the agents that Nova installs, works at once with its free models, and signs in for others. "Do we also have opencode, make sure we do, make sure in model picker as well" (29 December).

**There:** the driver (`crates/nova-agents/src/acp/opencode.rs`), install, update and going back (`makers.rs`, `nova-host/src/updates`), free models before a sign-in, "Try again" when its list does not load, helpers of its own, and a pretend OpenCode (`tests/fake/opencode.rs`). 75 tests, the most of all pieces beside local models.
**Not there:** never run with the real program. We know of no whole run of this head. The base knows OpenCode only when somebody adds it by hand.

**Rules**
- It is one of the seven, like the others (8). What it cannot do stands in one short line.
- The list shows only agents that were added (57), with one "Add an agent" at its foot (58) and no effort words beside a name (57).
- The first start asks one thing at a time (85). So no new page for it there.
- Ask before commands, Auto and Bypass as with the others. Bypass answers once and leaves no lasting permission in the person's project.
- Its installer and its commands were read in December. Read them again on its own pages.

**First step:** `crates/nova-agents/tests/drivers/opencode.rs` with the pretend program.
**Proven when:** all 75 are green on Linux and Windows, and a made-up first start installs, chooses a free model and gets an answer. A real run is the lead's.

## 7. A running site of one computer, opened on another

No code. The nearest is `naid/page-from-afar`, in work: it opens a **page file** of another computer with all that lies beside it. **Large.**

**For a person:** "I want to be able to open that wherever as well", about a site on localhost (29 December). They copy a link in the menu of any tab, open it in Nova on another computer of theirs, and see the same living thing. No port, no address, no setting.

| The tab | What the other computer gets |
|---|---|
| A page of the web | that address, as today |
| A site that runs on this computer | the living site, over the line between the two, with its name and "on Studio" |
| A session, a file, a drawing | that thing, where they may see it |

"Studio" is a made-up name of a computer. When it cannot be shown, one line says "Studio is asleep" or "This site is not running on Studio" with "Start it". Never an error of the browser.

**Rules**
1. The link holds no key and gives no right. It names the computer and the thing. Outside Nova, or for somebody who is not connected, it opens nothing.
2. Own computers: always. A partner in a shared session: only a site that somebody opened or sent there, only that one, until the session or the person ends it. Any other guest: never.
3. Only what answers as a page is carried, never another door that happens to be open, as a database. This is asked at each connection.
4. The other computer listens to itself only. Each site has a name of its own there (`....localhost`), so that two sites share no sign-ins.
5. A site that reloads itself while one builds has to work (web sockets).
6. A copied link of a web page is its address, never letters of Nova (27).

**There to build on:** `window/src/pages/ports.rs` finds what runs here and shows a page. The line between computers is `nova-link` and `nova-road`.
**First step:** the carrying alone, in the engine: two real engines in one test, a made-up site at one, a request at the other. Red first. The window comes after that, partners last, after piece 10.
**Proven when:** a page, its pictures and a web socket come through, a door that is no page is refused, a guest gets nothing, and the line breaks and comes back. Measure what it costs beside the site itself.

## 8. Several accounts at once

`naid/was-accounts`, 29 files, 6 with marks. And `naid/was-several-accounts`, 116 files, 98 with marks: the larger first try. **Large, begins with the study.**

**For a person:** two plans of one maker work side by side, one here, the other there. "Multi-accounts wasn't working. That's something I actually want to bake in" (29 December). "Allow multi-account systems ... just in case we're on the same computer as multiple people" (30 December, 66).

**There, in `was-accounts`:** Nova notices that the second sign-in is the first account again ("This is Account 1 again", "Sign in to another"). It asks one time whether old sessions go on with another account. The rules that the person gave every session come along. 15 tests. No reader, and no whole run. Its last mend was seen red without it, never green after it.
**There, in `was-several-accounts`:** an account for each session, remembered by the project, the same for a helper (`Act::AccountHere` in `nova-model/src/act.rs`, `own_accounts` in `thing.rs`, `nova-desk/src/accounts.rs`, `swap.rs`, `models.rs`, `nova-host/src/accounts.rs`, `turn.rs`, and the `account` word of the tool `start`). At a limit the card names the other accounts with what is left. One reader found no fault. **All else on it is other work of those days:** updates, helpers, signs, long talks, pictures. Leave it out.

**Rules**
- 66 wants a study first: several accounts of one person, and several people at one computer. Begin no code before the lead said yes to it in the issue.
- Nova never changes the account by itself when a limit comes. The makers' terms forbid going around limits. A press of the person is the line (65).
- Each account lives in a home of its own, made by the maker's own program. Nova reads no sign-in file.
- Where the plan ran out one can switch the account or the provider (65), and the card stays as clean as it is (63).
- An account that was removed is never replaced in silence by another one.
- Plans through OMP are in the base already. They are newer than this work, so look at them first.

**First step:** the study: who signs in where, what the list of models shows, what two people at one computer see of each other's sessions (nothing is the safe answer).
**Proven when:** with two pretend accounts two sessions work at the same moment, each with its own, and a restart, a helper and a limit keep it so.

## 9. Bookmarks and the list of sites, the same on all computers

No code. **Large.** Passwords are not part of it, they are in work on `naid/bring-over-passwords`.

**For a person:** what they mark on one computer is there on the others. "Importing, saving in ours and having that unanimous across devices is the most important part" (28 December).

**Rules**
- Bookmarks first, as they prove the road with nothing at risk. Then the list of sites. That goes over with one word only: the person has an account there.
- What travels: address, name, folder, when, or gone. The last word counts, also "gone". A time in the future counts as now.
- Only `http` and `https`. Never an address with a name or a password in it.
- "Has an account there" is not "signed in here", and it gives no agent anything. Which agents may use a sign-in stays with each computer. Joining widens nothing.
- Between the person's own paired computers only. Never to a guest, never through a server that keeps it.
- What one computer removed does not come back from one that was away for a month.

**There to build on:** bookmarks live in the window's own store beside the places one visited (`window/src/pages/known.rs`, `kept.rs`). What Nova remembers about the person goes between computers already: `Act::Know` in `nova-model/src/act.rs`. Go the same way.
**First step:** a test with two made-up computers: mark here, see it there, remove it there while this one is away, and it is gone here.
**Proven when:** a storm of marks, moves and removals on three computers, with lines that break, ends with the same list on all three. 10,000 bookmarks make no picture slower.

## 10. A true shared workspace

`naid/was-shared-workspace`, 6 files, all with marks. **Large, the largest of all.**

**For a person:** they invite a partner to a project, and not a guest to a chat. "It needs to become a true shared workspace experience" (29 December, decision 26).

**There:** two red tests that say what is wanted: `partner_sees_settled_history_and_works_in_one_project` (`crates/nova-host/tests/rooms.rs`) and `partner_invitation_shows_project_and_command_access` (`window/src/rooms/tests.rs`). The other seven tests and the code on the branch are about the names behind `@` in a shared session. The base has that by now, so leave them out. Nothing else of the partner is built: `May` in `nova-model/src/rooms.rs` has Read, Write and Ask.

**In the end one can**
1. Invite somebody to the project as a partner. One line under the choice: "Works in this project as you do, commands too." One press ends it.
2. The partner sees the project: its sessions, old and settled ones too, their whole talks, the files, the changes, and what Nova remembers for this project.
3. The partner gets the folder on their own computer with one press, "Get the project": from GitHub where they may, else straight from the other Nova, with its history.
4. The partner's own agents work there, on the partner's plans, in the partner's copy. Their sessions stand in the same project on both computers, with name and computer.
5. All agents of the project can talk to each other, whoever's they are.
6. They make a plan together, and each step names whose agent takes it.
7. Changes go to and fro as a card: look, take over, undo. Never by itself into somebody's folder.

**What never goes over, to a partner too:** other projects. The Inbox and all mail. Pages one is signed in to, passwords, keys, accounts of the makers. What Nova remembers about the person and not about the project. Nova's own talk. Files that git leaves out are named and not sent.

**Said openly:** a partner who may ask the agent can run commands on that computer through it, in the way the session is set. The person who invites chooses that. The popup says it, it stands at the head of the session, and it ends with one press, also in the middle of a turn. A guest of today stays as closed as today.

**Steps, each a piece of its own:** (a) the fourth choice "partner": 1 and 2. (b) Get the project: 3. (c) The partner's sessions in the same project: 4 and 5. (d) Changes to and fro: 7. (e) A plan with names: 6.
**First step:** the study for (a): a list of every question and act of the engine, with what a partner gets. What is not on it is no.
**Proven when:** the two tests are green, and in each step a third one who lies asks for everything that is not of this project ten thousand times and always hears no. Issues 667 and 684 hold for it too.

## 11. A repo beside the talk

No code of its own. The drawing and the plan are not public, this is what counts of them. **Large. Step 1 alone is middle.**

**For a person:** they read the project, its changes and its pull requests in one half beside the talk. "View repo natively, toggle stuff natively ... repo pull it, give a link" (29 December). It is no editor to live in: the agent writes, the person reads, decides and switches.

1. **Paste a link** to a repo, a pull request or an issue into the box. Nova asks once where it goes, fetches it, and it is a project. A pull request opens as its change, an issue as the first words of a session.
2. **One half for all of it:** the tree at the left, the file or the change at the right, the talk stays. One tree for both: all files or only the changed ones, by one press, and the changed ones are marked. From a changed file to the whole file it unfolds in place, at the same line. From there to its folder, to the pull request with its checks and remarks, and back, with one arrow and without a new tab for each.
3. **Press instead of typing:** another branch, fetch, pull, push, keep or drop a part, open a pull request, merge once it is green.
4. **Point at a line** and say something about it: it goes to the agent of that talk.

**There to build on:** `crates/nova-changes`, `window/src/changes` (the change read like a pull request, keep and undo, commit, open a pull request, its checks), `window/src/files`. **Missing:** a repo from a link, tree and change in one half, branches, fetch and pull by a press.

**Rules**
- Through `git` and `gh` as the person has them, never their sign-in files. Nothing goes out (push, pull request, merge) without a press.
- A press that can lose work says so first and has an Undo. A merge has none and says so. When a pull conflicts nothing is pushed: one line says it, and one press gives it to the agent.
- 50,000 files open in under 100 ms and scroll under 8 ms. Nothing is read that is not in sight. It works for a repo on the other computer too.
- Work on code is proven by tests, numbers and the change itself (61). This is where one looks at them.

**First step:** step 1 alone. The first test: a link to a made-up repo on the disk becomes a project, twice the same link opens the one that is there, and a folder that is in the way is never written over.
**Proven when:** that holds for a repo, a pull request and an issue, with a pretend `gh`. For step 2 make a drawing in three widths first. The owner looks at it before anything is built.

## 12. Swarm: several agents, one goal, one number

`naid/was-swarm`, 20 files, 7 with marks. **Large.**

**For a person:** they give a goal and a command that measures it. Several agents "give themselves roles", share what they found and "hill climb on their own" (28 December). The best result can be taken over.

**There:** the engine: the board where agents take a part, claim an idea, post a finding and try (`crates/nova-host/src/board.rs`, `nova-model/src/swarm.rs`, `docs/swarm.md`). Only Nova measures. Each works in a copy, the best one is kept. 22 tests: a forged score, a changed check, a kill in the middle, the end of time, attempts or plan.
The `swarm.rs` that the base has in `nova-host` is something else: the line in which helpers wait for room.
**A fuller state, not laid on the newest base:** `naid/was-swarm-window`. It has a window too: "Work as a team", the form, the view of the work (`window/src/talk/team.rs`), 40 tests for it and a page for people (`docs/teams.md`). We do not know how its tests ended.
**Not there:** the line that climbs, a judge for goals without a number, neighbours over several computers.

**Rules**
- A feature for everybody who has Nova, of its own, and not the same as a goal of one session or as helpers.
- The check is out of the agents' reach. A second one that nobody saw may decide at the end.
- Up to four agents see all. From five on each sees the best attempt and three others.
- It never overloads the computer (12). It ends with the time, the attempts or the share of the plan, whatever comes first. The project stays untouched until "Take over".
- The view follows what was decided for helpers: a plain list beside the talk, one line each, a press opens that session (18, 38, 71, 72). No tiles, no ring.

**First step:** the study: compare the two states, choose one, say what goes. Then the engine tests of the chosen one on the newest base.
**Proven when:** a made-up task is solved with pretend agents, the engine is killed in the middle and goes on, a cheating agent gets no score, and 30 agents keep a computer usable. The owner looks at the window before it goes out.

## 13. Pages an agent opened close when its work is over

`naid/was-pages-close`, 20 files, 8 with marks. **Middle.**

**For a person:** no row of tabs is left behind by an agent. "Closing tabs as soon as its out of the workflow" (29 December).

**There:** pages that came by themselves for an agent leave their tab when its work is over (`crates/nova-desk/src/behind.rs`, `window/src/pages/mod.rs`), and their row opens them again. One stays when the person pressed in it, went to it, pinned it, or it plays, loads something or holds words that were not sent. A page that lost its program tells its agent so. The tests for this are good. Those in `tests/mac/speed.rs` are measurements and not needed.
**Not there:** nobody read it, and it is older than 49.

**Rules:** tabs close after 12 hours with "Bring back" and "Never", and the time can be changed (49). This has to be one thing with it: the same "Bring back", and "Never" holds here too. What the person took is theirs. A session that waits for a helper or an answer is not done. `naid/pages-put-away` changes the same files: begin after it.
**First step:** the four tests in `crates/nova-desk/tests/opens.rs`.
**Proven when:** they are green with 49 switched on, off and on "Never", and a page with a half-written form is still there.

## 14. Models on one's own computer, from nothing

`naid/was-local-models`, 77 files, 48 with marks. **Large.**

**For a person:** one row "A model on this computer". One press gets what is missing, downloads a model that fits, tries it, and it stands in the list. "Let people add local models as providers". "It should be easy to plug in and work from 0" (28 December).

**There:** looking for Ollama, LM Studio and llama.cpp, what fits, the download that goes on after a break, the try, freeing memory, deleting (`crates/nova-host/src/local.rs` and `local/`, `nova-model/src/local.rs`, `nova-desk/src/locals.rs`, the run with a local model in `nova-agents/src/omp.rs`), a pretend maker (`pretend_local.rs`), the row in the window. The tests are `nova-host/tests/local.rs`, `nova-desk/tests/locals.rs` and `window/src/control/local_tests.rs`. **Leave out** what came along: `updates.rs` and its tests, `window/src/helpers`, loops, words for a helper.
**Not there:** its whole run had 13 reds, two of them its own. No real model was ever run. An address of one's own has no field in the window.

**Rules**
- Never overload (12): a model is offered only when it fits and 8 GB or a third of the memory stay free, whichever is more. One in memory at a time.
- A download starts only with the press that names its size. It can be stopped and goes on later.
- A model counts once it read a made-up file with a tool. Before that nobody knows.
- Give it enough to keep in mind, 64,000 tokens where it fits and never under 32,000. Tell the same number to the program that runs the agent. Never change the person's own settings of Ollama.
- In a run with a local model **every** other provider is off, also for titles, helpers and shortening. The words are "Runs on this computer", never "nothing leaves", as a search on the web still goes out.
- Only addresses of this computer. A key goes into the system's store. A model that runs in a maker's cloud is none of these.
- No `sudo`. An installer is seen before it runs. It says that a small model is weaker, in one line.
- In the list it looks like every other model (57).

**First step:** the study: which of the 48 marked files belong to it at all. We think about half. Read the names and sizes of the models anew, they are from December.
**Proven when:** all states run with the pretend maker: nothing there, no room, a download that breaks, a model without tools, two sessions at once, a restart. A real one is the lead's, with the owner's yes to the download.

## 15. Memory that tidies itself at night

`naid/was-memory-tidies`, 49 files, 11 with marks. **Large.**

**For a person:** what Nova remembers stays short and true by itself, and one can take back what a night did. "Just saving the important things" (29 December).

**There:** the night (`crates/nova-host/src/decisions/night.rs`), moments that can be taken back whole or line by line (`crates/nova-store/src/moments.rs`), sentences with an end ("away until 10 January"), two forms (who the person is for Nova's own agent, how to work for a session), and a storm that checks eleven rules in random order (`storm.rs`). 39 tests. The base has only a simple order for what came into the Inbox.
**Not there:** nothing in the window. In its last storm **13 of 200 rounds broke a rule**. Causes: forgotten words were still in a sentence that waits (3), a sentence older than 30 days could not come back (5), two rules of the storm were wrong themselves (5). The mends are on the branch and never ran.

**Rules**
- What the person said is never put to sleep and never changed. It is only made one with the same words said again.
- At most a fifth changes in one night. Every change is a line with before and after, to be taken back for 30 days.
- What the person forgot is in no line and no other sentence. Nothing that looks like a secret is kept.
- Only on power, when nobody was at the computer for 30 minutes and no agent works, only when something new came. One short question to a small model of a plan they have.
- It does nothing in sight and asks nothing. One switch turns it off.
- The page for it is the Memory page (43), without colours (42). Whoever builds that owns the look. Issues 731 and 741 work on the same store: read both first.
- **The newest base has moments of its own by now** (`crates/nova-store/src/moments.rs`, `nova-model/src/moments.rs`): what came in one go, taken back whole or line by line for 30 days. Use those. Of the old branch take the night, the sentences with an end, the two forms and the storm, not its `moments.rs`.

**First step:** the storm, with its rules put onto the moments of the newest base, 200 rounds with the seeds told, before any mend.
**Proven when:** ten thousand rounds are green, planted faults are found, and a made-up memory of 600 sentences with 60 doubles has at most 5 of them after three nights, with none missing that the person said.

## 16. Safari

`naid/was-safari`, 18 files, 8 with marks. **Middle.**

**For a person:** they point at Safari's folder, and bookmarks and the pages they use come over. In a sign-in the passwords of the Mac are one press away. "Safari: just clone it" (28 December).

**There:** the reader of the folder (`crates/nova-pages/src/mac/safari.rs`, `others.rs`), the way when macOS keeps the folder shut, with "Open Settings" and going on by itself after that (`window/src/pages/brings.rs`), the list of the Mac's own passwords at a field (`mac/passwords.rs`). 6 tests. **It was never compiled**, so nothing is known to work.

**Rules**
- The person chooses the folder in the system's own panel. Full access to the disk is asked for only when that is not enough, and one line says: "Agents could read those files too. You can switch it off after."
- Sign-ins of Safari do not come over. Passwords come through its export, or through the system's own list. Nova sees nothing of that list.
- That list is opened by a name in the system that Apple does not document. Where it is gone, the button is not there.
- Never through an agent. The sign is Safari's own (36, 89).

**First step:** compile it on a Mac runner, then `the_folder_of_safari_gives_its_bookmarks_and_the_pages_one_was_at_most`.
**Proven when:** its tests are green on a Mac and there are pictures of the three states: chosen, shut, nothing in it. The real folder is the owner's to try.

---

## Five small mends

| Branch | What a person gets | Holds | First step, and proven when | Size |
|---|---|---|---|---|
| `naid/was-half-downloads`, 10 files, 1 marked | Parts of broken downloads go at the next start. A file on a disk that is away keeps its row | `crates/nova-pages/src/parts.rs`, 3 tests that never ran. It looks through no folder, it deletes only what its own list names | The 3 tests. A part that another Nova is still writing stays | small |
| `naid/was-pairing-says-why`, 37 files, 21 marked | Pairing says whether the digits, the link or the internet was wrong | Only `crates/nova-road` belongs to it (`Unpaired` in `exchange.rs`, `Ask::Why` in `control.rs`), and its words in `window/src/devices`. **`crates/nova-setup` is a copy from piece 5, the signs of computers are other work.** The long walk of two computers in `devices/round.rs` was never compiled in its last state, but is worth having | The tests in `nova-road/tests`. Each reason has its line, an older engine still says something true, and no reason helps somebody who guesses digits | small, the walk middle |
| `naid/was-big-changes`, 15 files, 4 marked | After a change of branch, a pull or a rebase a turn shows only its own work. One line says "60 files came with another branch" | `crates/nova-changes/src/came.rs`, `pairs.rs` (moved files stand once), 20 tests, two of them for speed | `nova-changes/tests/big.rs`. Undo on another branch touches nothing that it cannot tell, and 5,000 files stay quick | middle |
| `naid/was-handover-note`, 25 files, 4 marked | Another agent that goes on knows what was asked, decided, changed and what failed last | `crates/nova-host/src/brief.rs`, 6 tests. No model writes it. At most 48 KB, the person's own words first. The base tells the talk in a simpler way | `nova-host/tests/handover.rs`. It is told once, also after a restart, and never looks like words of the person. It fits 65 and 69: ask in 728 and 733 who has it | middle |
| `naid/was-faster-search`, 10 files, 7 marked | Search in one project finds that project's own, also after a session moved, and one long talk does not fill the list | `crates/nova-brain/src/ask.rs`, `nova-host/src/brain.rs`, 9 tests. Green on a Mac. **That it is faster was never measured** | Measure the base first with a large made-up store. Then its tests. Take it for being right, and for speed only with numbers. A session never shows up in a project it left | middle |
