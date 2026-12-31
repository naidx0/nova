# Letters: what one does with them in a day, there and here

For decided 80: "you can actually do that here as well ... Just a very very fluid workflow."

**How the order was made.** Google publishes no numbers for its own mail. A study of a large mail program found that about one letter in ten is answered, answered to all or forwarded, and that a quarter of those answers come later than the first look ([Characterizing and Predicting Email Deferral Behavior](https://arxiv.org/pdf/1901.04375)). So reading comes first, then clearing, then answering. The order below that is an estimate, not a measurement.

**How presses are counted.** From the open letter, or from the list where it says so, by the shortest way that is there, with the mouse and then by keys. The words that one types do not count, and a key with Ctrl is one. Google's keys work only after they are switched on in its settings ([its list](https://support.google.com/mail/answer/6594)). The presses at Google are counted from its help and not measured in an account. "Before" is Nova 0.0.11, "now" is what this branch builds.

| | What one does | At Google | Nova before | Nova now | |
|---|---|---|---|---|---|
| 1 | Open a letter from the list | 1, 1 | 1, 1 | the same | |
| 2 | On to the next one | 1, 1 | 1, 1 | the same | |
| 3 | Put it away so that the list is empty | 1, 1 | 1, 1 (`E`) | the same | "Clear" moves nothing in the mailbox |
| 4 | Look for a letter | 1, 1 | 1, 1 (`/`) | the same | |
| 5 | Answer the one who wrote | 2, 2 (`R`, Ctrl Enter) | 2, only where Nova found that somebody waits. All others: not here | 2, 2 (`R`, Ctrl Enter) | **Gap 1** |
| 6 | See to whom it goes before it goes | 0 | not here | 0 | with gap 1 |
| 7 | Take a letter back that just went | 1, for 5 to 30 seconds ([Google](https://support.google.com/mail/answer/2819488)) | not here | 1, 1 (`Z`), for 10 seconds | **Gap 2** |
| 8 | Go on with a letter that one began | 2 | lost with the window | 1, also after a restart and at another computer | **Gap 3** |
| 9 | Answer to all | 2, 2 (`A`) | not here | 2, 2 (`A`) | **Gap 4** |
| 10 | Write a new letter | 2, 2 (`C`) | not here | 2, 2 (`C`) | **Gap 5** |
| 11 | Find an address by some letters of the name | 1 | not here | 1 | **Gap 6** |
| 12 | Attach a file | 3, or drop it | not here | 3, or drop it | **Gap 7** |
| 13 | Forward it, with its files | 2, 2 (`F`) | not here | 2, 2 (`F`) | **Gap 8** |
| 14 | Add somebody who only reads along, seen or not | 1 | not here | 1 | with gap 5 |
| 15 | Put it off until tomorrow | 2, 2 | 1, 1 (`L`) | the same | |
| 16 | Give it to an agent | not there | 1, 1 (`S`), or drag it | the same | |
| 17 | Have an answer written, and send it as it is | 2 | 2 | 2 | It lies in the box, only the person sends it |
| 18 | Open or keep a file that came with a letter | 1 | not here, "Open in Gmail" leads there | not yet | The next gap. It needs a place for the files and a look at what is dangerous to open |
| 19 | See pictures and the look of a letter | 0 | words only | not yet | Pictures from outside tell the sender that one read it. That wants a decision |
| 20 | Send it tomorrow at eight | 3 | not here | not yet | A computer that sleeps then does not send, and it has to say so |
| 21 | A signature | 0 | not here | not yet | Small, after these |
| 22 | Bold and lists in one's own letter | 1 | not here | not yet | Words go as they are typed |

## What does not go here

| What | Why |
|---|---|
| Archive, delete, spam, labels and stars in the real mailbox | A question to the owner. Nova changes there only "read" and "unread" |
| Drafts that also lie in Gmail's own Drafts | They would have to be written into the mailbox with each change. Nova keeps its own |
| The list of contacts at Google | A new right. Names come from the letters that are here, first those to whom one wrote before |
| Files larger than 25 MB through Google Drive | A new right. Google takes 25 MB in one letter ([Google](https://support.google.com/mail/answer/6584)), and Nova says so before it goes |
| Filters, out of office, sending in another name | Settings of the mailbox, once in a year |
| All this through a mail service that is connected only by its own tools | They offer what they offer, and most can answer one letter. That stays as it is |
| Letters by an agent | No agent has a tool that sends. It may write into the box |
