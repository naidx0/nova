# The words in Nova

What a person reads in Nova is written the way the apps are written that they use every day. The test for each line: somebody who never saw Nova knows at once what it means.

## The rules
1. A button is one or two words and begins with a verb that everybody knows: Resume, Retry, Import, Undo.
2. A sentence says who does what, in everyday order, in at most twelve words.
3. One thing has one name, everywhere. The names are in the table below.
4. Say what happens, and when: "Resumes automatically at 15:51".
5. Nobody has to guess what "it" is. Name the thing, or leave it out.
6. A line that only says what one sees anyway is left out. No page explains itself.
7. An error says what is wrong, then what to do: "No connection. Check your internet."
8. What is private, deletes for good, costs money or gives an agent more rights is said in full, in the same plain words.
9. US spelling, sentence case: "color", "canceled", "New session". Contractions are fine: "can't", "isn't".
10. The same button has the same word everywhere. Where the sentence and the sign beside it both say who, the name goes.
11. A line about a step of an agent is at most a verb and a thing: "Read till.ts", "Ran 46 tests".
12. No exclamation mark, joke, "please", middle dot or long dash.

What only an agent reads follows none of this: the tools, the prompts, the pretend agent. What a person types is understood in the old words and in the new ones.

## Terms
| What it is | We say | We do not say |
|---|---|---|
| Work with an agent, and all that was said in it | session | talk, chat, conversation, thread |
| One thing that somebody wrote in it | message | words, what you said |
| An agent that works for another one | helper | who helps, crew |
| What an agent was given to do | task | order, errand, what it was to do |
| To put away what is finished | settle, settled | put away, archive |
| To continue what was stopped or paused | Resume, resumes | go on, goes on, let it go on |
| To begin something | Start, starts | begin, begins, at it |
| To do again what failed | Retry, or "Try again" in a sentence | once more, anew |
| To do again what is done | Run again | Redo |
| To stop and start the same thing | Restart | start it again |
| To go back on something done | Undo | take back, take that back |
| To call off what has not happened yet | Cancel, canceled | take back, do not |
| To take away a right that was given | Remove | take back |
| To take over a page or window, and to give it back | Take over, then Resume | hand back |
| To leave something out | Skip, skipped | leave out, left out, carry on without it |
| To take somebody's result | Apply | take, take over |
| To refuse a result | Discard | leave, leave it, throw away |
| To say yes to an agent, or no | Allow, Don't allow | let in, let it, do not allow |
| Without anybody pressing | automatically | by itself |
| What is being worked on | working, in progress, running | at work, at it, goes on |
| What has to happen first | Waiting for ... | waits for ... |
| What did not work | failed | went wrong, broke, did not come |
| A computer with no connection to this one | offline | away, gone |
| A computer or program that is connected and silent | not responding | not answering, does not answer |
| The limit of a plan | plan limit, "Plan limit reached" | the plan's limit, is used up, rests |
| When that limit is over | resets | opens again, new again |
| A photo, drawing or screenshot | image | picture |
| The numbers that connect two computers | code | digits |
| How much an agent remembers of its session | memory | context |
| To make that smaller | Compact memory, Compacting memory, Memory compacted | shorten its memory, compact context |
| What Nova remembers of a person | Memory | what is known |
| How long a model thinks | effort | how hard it thinks |
| One email, several | email, emails | letter, letters, mail |
| All emails of one exchange | thread, in the Inbox only | talk |
| An answer to an email | Reply | answer |
| An answer to an agent's question | Answer | say |
| A service, site or program with a sign-in | connection | |
| To set one up | Connect | let in, add a way |
| To get things from a file, browser or computer | Import | bring over, bring in, come over |
| To get a newer version | Update | change over, get the newest |
| To get a program | Install where Nova does it, Download where a page opens | get it |
| To take a program off the computer | Uninstall | take off |
| The computer's own safe for passwords | Windows Credential Manager on Windows, a file only this Mac can read on a Mac (it is not the keychain), credential store on Linux | key store |
| How one knows that a task is done | Done when | how to tell it is done |
| To write to an agent once more | Ask a follow-up | say something |
| What is not asked about any more | Always allow, then Remove from always allowed | stop always allowing |
| A step that waits | the time that is left: "Connecting, 20 s left" | gives up in 20 s |
| Helpers that wait until the computer has room | Waiting for free memory, 2 ahead | waits for room |
| Shortcuts on the keyboard | keyboard shortcuts | keys |
| How Nova looks | Appearance, theme | look |
| A part of the window with its own tabs | pane | half |
| A session with other people | shared session | room |
| A page or window that an agent uses | "Nova is using this page" | has it, lent |
| To let an agent see or use a window | Let an agent use a window, then Stop sharing | lend, take back |
| The folder of its own in which a helper works | separate copy | its own copy, its copy |
| Two changes that do not fit | conflict | clash, does not fit |
| Something that runs at set times | routine | what happens by itself |

Session, helper, settle, "needs you", Inbox, Library and Memory are the owner's own words and stay.

`crates/nova-desk/tests/never.rs` reads the sources and is red when one of the words on the right comes back into something a person reads.
What an agent reads, what is stored or sent and what a person types is named there, each with its why.
