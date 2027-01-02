# What goes wrong here

From about 150 findings of those who read each other's pieces for 0.0.10, sorted by kind. Nearly all of them were in pieces whose own tests were green. For each kind: what to try, and one that really happened.

## 1. It says something that is not so
The most frequent one. A line stands on while the thing is over, or the other way round.
**Try:** let it fail, stop it, let it end while nobody looks, restart Nova in between. Read each word on the screen again.
**Was so:** a helper that failed after it was put away said "Set aside". "Read 97 files" when one of them could not be read. "Nova does not run" about one that was just beginning. A page went on showing the numbers of a file that was gone. Nova called a page asleep that ran on, because a picture of it was still awaited, and the engine draws none of what nobody sees: the test asked Nova, and only the site that the page called knew better.

## 2. What was stopped comes back
Something that waits (a switch, held words, a wake) is not taken back with the stop and begins later.
**Try:** stop in each moment: before it begins, while it waits for a line, just before its end. Then wait, restart, say one more thing.
**Was so:** a helper whose model was to change went on with the other model after the person had stopped it.

## 3. Twice, or never
A line breaks between doing and "done".
**Try:** send the same act with the same id again. Kill the engine right after the act. Two windows at once. Sleep and wake.
**Was so:** a helper got its task twice when the tools asked again. A stop that found nothing kept no receipt, so the second one ended the words after it.

## 4. It tells or lets somebody more than it may
Guests of a room, programs at the door, another computer, a page that an agent wrote.
**Try:** each new field of a row: does a guest get it? `no_field_of_the_row_tells_a_guest_what_was_before_they_came` names them all and does not compile without yours. Two refusals of different words tell something too. Narrow the rights while it works: does it hold in this turn already? What came from a tool, a page or a letter never stands there as if the person had said it.
**Was so:** a guest saw command lines of the owner from before the invitation, and which computers they have. A program that may only read spoke into a session that still ran without asking.

## 5. Red only where two pieces meet
Git joins them without a conflict and each was green.
**Try:** build after each join, also when git was content. Look for lists that both have grown: `const ALL` in `can.rs`, the tools and their limits in `thrift.rs`, the fields in `guest.rs`, tests that build a struct by hand. Where one side worked a value out and the other works it out anew some lines below, the second one wins: read the whole function after a join, not only the places that git shows.
**Was so:** two features in one `Cargo.toml`, "duplicate key". The text of an issue was put together from old and new, and a line that came with the other piece read the new part alone again: its description would have gone at the next look. Tool lists of 6200 that were under it apart and over it together. `shaders.bin` is never joined by hand: take one side and let `Test: windows:window:test(shaders::)` say whether it fits.

## 6. Only on the other system
**Try:** `window-types.sh` for both. Paths with `C:\`, `C:/`, `\\server\share`, blanks and `~`. A file that is open cannot be deleted on Windows. A pipe with the name of a file. As root no file is forbidden, so a test of rights is green for nothing.
**Was so:** a file on the drive `D:` called somebody named "D" in a room. An import used on a Mac alone was a warning on Windows, and the run was red. A number of a program that Windows gave again at once: 2 of 20 rounds were red, and no single one. A run whose tests were through and that did not end: a program that a test had left behind held the end of its pipe. A test that ended the Windows Terminal by number took the whole machine with it, for that is one program for all its windows.

## 7. By the clock
**Try:** search your test for a number of milliseconds. It waits for a thing that happens and not for a time. A time is compared with another one measured in the same job.
**Was so:** a mail test that gave the disk five seconds, and one that gave a machine at GitHub 0.6 ms. The other way round too: 20,000 rounds took half a second on Linux and five minutes on Windows, where the shortest pause is some 15 ms. Bound rounds by a time.

## 8. It works on without end
**Try:** leave it alone for a minute, covered and in front, and look at what it does. A loop that wakes itself after each write. A file that is asked for again with every picture. Ask what happens at 200 sessions and in a talk of 3000 items. Whoever is in the middle of three: put it away, stop it, let it fail. Do the other two hear of it?
**Was so:** with one lost helper Nova called all computers every minute for ever. A list was sorted anew at each letter. **Two sessions that asked each other woke each other without end, and each round was a paid turn on both sides**: the check for circles knew only of those who wait now, not of answers that are still owed. Where sessions can wake each other, let chance start, ask and stop some of them, and ask that all come to rest.

## 9. For one agent only
**Try:** all seven: Claude Code, Codex, Antigravity, Grok Build, OMP, Devin, OpenCode. What one cannot do is said in one short line. What they share is in `nova-agents`, so a change for one often changes four.
**Was so:** "default" as the name of a model, which only one of them knows. A command that vanished from the list of Codex ended its helper.

## 10. The test does not ask what its name says
**Try:** take the change out once. If the test stays green, it is none.
**Was so:** a test that asked the default of the kit in place of what the window sets. Twelve of thirteen mends had a test that went red without them, and one had not: only taking them out showed which.

## 11. One can see it, but not in the pictures that were taken
**Try:** the smallest window, a long name, nothing there, a hundred, each of the four looks, a row that comes in while the pointer is on the one below.
**Was so:** a new sign in black on black, because its file lacked `fill="currentColor"`. An address that ran into the next column. Rows that moved under the finger after the first tap. In a talk the list knows the height of a row from the picture before, so a row that gets lower in the same picture in which another comes took the whole page down by the difference. And a place to which one scrolled says nothing of movement: count where the same line stands in two pictures.

## 12. In what we write ourselves
No folder, name or address of a person in a commit, an issue or a file. No long dash and no middle dot in what a person reads. A push ends the run before it on the same branch: look whether one still goes.
