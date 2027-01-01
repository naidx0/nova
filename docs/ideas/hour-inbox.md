# An hour with the Inbox: the morning after a free day

For #748. One person, one mailbox at Gmail, tickets in Linear, and six agents that went on while nobody was there. All of it is made up. The hour was written down before it was played, in the order in which it happens and not by feature. What goes wrong belongs to it.

**What lies there at 8:40:** 120 letters since the evening before the free day, nine tickets, two questions of agents, one agent that failed, two that are done. Of the 120, ten wait for a word of the person, five are from people and want nothing, 43 come from programs, and 62 went to many at once.

## The hour

### What is there

1. Nova opens where it was closed. One sees at once that something waits, and how much.
2. To the Inbox.
3. Who waits for me? One reads down the lines and looks for names, not for titles.
4. How much is it altogether, and how much of it can I forget?
5. One letter that one does not remember: the pointer rests on it, and one knows what it is about without opening it.

### What can go

6. Everything that went to many: one glance, then away with all of it at once.
7. What programs wrote: the parcel, the receipts, the builds. One wants to keep the table on Saturday in mind, the rest goes.
8. One went too far and wants the last one back.
9. Three people wrote only "thank you" or "here are the photos". Read and away.

### The agents, before they stand still any longer

10. Two agents ask something. One wants to delete old labels: yes.
11. The other one asks by which year: one of three.
12. One failed at night because of a key. Why, and what now?
13. Two are done. What did they do? Away with them.

### Three answers

14. Dan, lunch on Friday: read, one line, send.
15. The next one is there by itself: Cleo, is 300 g right? One line, send.
16. Mira, prices on the first page or only in the shop? One wants to read again what was said before, then answers.
17. A word was wrong in the last one. Back with it, mend it, send again.

### The letter with two files

18. Bo's lease: open it, see that two files came with it.
19. Look at the lease, at page two.
20. Look at the plan with the door.
21. Back to the letter, without looking for it.
22. Answer that it will be signed by Thursday.

### One that an agent is to take over

23. Elif's three offers: one reads two lines and wants somebody to compare them.
24. To an agent, with a few words of one's own: which one, and why, in five lines.
25. On with the next one, and not into the session of the agent.
26. The agent is done: one sees it at the letter.
27. What it made becomes the answer to Elif. Read, change one word, send.

### A meeting

28. Greta invites: Thursday at ten, or eleven? What else is on Thursday?
29. Say yes to ten.
30. A meeting of the day before was written down and came in by itself. What was agreed, and what of it is for me?

### A code

31. Now the bank, in a page. It wants a code that it sent by mail.
32. The code is here: into the clipboard, and back to the page.
33. It was used and is no letter that anybody wants to keep.

### What does not belong to today

34. Ines wants three receipts until Wednesday: tomorrow at eight.
35. Pavel's jam has not come. He never wrote before. Does one see him at all among 120?
36. Two tickets have my name on them. One is answered, one becomes work for an agent.

### One that one wants to find again

37. How much pressure did the boiler in the barn want? Nils wrote that weeks ago, and it was put away.
38. Found, read, and back to where one was.
39. The sentence of Mira: when was that with the photographer?

### Nobody waits any more

40. One looks once more: does anybody wait? Nothing is left, and Nova says so.
41. Mira answers at once. One sees it without going there.

### The same beside a session

42. One works with an agent on the opening day. Mira's letter belongs to it: the Inbox comes beside the talk.
43. The list alone. The pointer on a line says what it is about.
44. One press, and the letter has the side. "Back" stands at the top left.
45. Into the box of the session with it, and a few words: put this on the first page.
46. Back to the list, at the same place.
47. A letter comes while one writes. Nothing jumps.
48. Dan asks where they go for lunch. One answers from there, without leaving the talk.
49. The Inbox goes, and the talk is as wide as before, with the caret in the box.

## Played

On `naid/0.0.12` a997ab370, 1440 wide, Ultra black, with a pretend mailbox of 120 letters, nine tickets and six sessions of pretend agents. No model sorts the letters here, only the rules do.

From "I open Nova" to "Nothing needs you": **46 presses, 16 keys beside what one types, and 9 looks for something.** A look is each time when one has to find a place again or a thing that Nova did not point at.

| Steps | Presses | Keys | Looks |
|---|---|---|---|
| Who waits for me | 1 | 0 | 0 |
| The three agents | 4 | 0 | 0 |
| The two tickets | 7 | 0 | 1 |
| Greta, Thursday at ten | 1 | 2 | 0 |
| Cleo, the paper | 0 | 2 | 0 |
| Bo, the lease with two files | 6 | 2 | 2 |
| Elif, given to an agent | 3 | 1 | 0 |
| Dan and Mira | 1 | 4 | 0 |
| The agent's words to Elif | 4 | 2 | 2 |
| The code for the sign-in | 5 | 1 | 1 |
| Ines, not today | 3 | 0 | 1 |
| Pavel, who never wrote before | 1 | 2 | 1 |
| The rest away | 3 | 0 | 0 |
| Does anybody wait | 7 | 0 | 1 |

### After rows 1, 2, 7 and 4

The same morning on `naid/hour-inbox` 84a74fb1: **39 presses, 18 keys and 5 looks.** What is not named here is as before.

| Steps | Presses | Keys | Looks | Why |
|---|---|---|---|---|
| The two tickets | 7, now 6 | 0 | 1, now 0 | Back from Linear the ticket stands open |
| Bo, the lease with two files | 6, now 2 | 2, now 4 | 2, now 0 | The tab of a file closes back to its letter |
| The rest away | 3, now 2 | 0 | 0 | One press for all 118 |
| Does anybody wait | 7, now 6 | 0 | 1, now 0 | Back from the session the ticket stands open |

The five looks that are left: two for the agent's words to Elif (row 5), one for the code (row 6), one for Ines and one for Pavel (row 3).

### After row 3

**39 presses, 18 keys and 3 looks.** Ines stands on top with her sentence, "Please send them until Wednesday.", so nobody looks for her. Pavel does not: of forty made-up letters of strangers (`crates/nova-brain/tests/strangers.txt`), all twenty that need an answer ask in a sentence of their own, and so do all twenty that sell something. "Clear all" leaves what a person wrote to this person alone until it is read, so he is the first of four that are left, and is found without a look.

### After row 5

**35 presses, 17 keys and 1 look.** What the agent made stands at the letter and at the ticket, so nobody looks for its session.

| Steps | Presses | Keys | Looks | Why |
|---|---|---|---|---|
| The agent's words to Elif | 4, now 2 | 2, now 1 | 2, now 0 | "Agent is done" with its words, and "Answer with this" fills the box |
| Does anybody wait | 6, now 4 | 0 | 0 | The ticket says what its agent did |

The look that is left is for the code (row 6).

What was not as written: the ticket is not answered in Nova, its press leads to Linear, and what one does there is not counted. The boiler was not found, and the half beside a session was played for itself and is not in the count.

Once more, after a change: in `window/`, `NOVA_PICTURES=<folder> cargo nextest run --locked --run-ignored all -E 'test(a_morning_with_a_hundred_and_twenty_letters)' --no-capture`. The steps with their presses stand in `window/src/control/came/tests/morning.txt`. `NOVA_STEPS=<file>` plays others.
