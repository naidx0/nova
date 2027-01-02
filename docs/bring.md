# Sessions imported from other programs

A person who worked in T3 Code, Claude Code, Codex, OMP or Grok Build goes on in Nova. The rules, and where each one lives.

**The original is never written to.** Logs are opened to read. The list of sessions of T3 Code is a SQLite file and is opened to
read as well. No sign-in file is opened, and nothing leaves the computer.

**No log is opened before a press.** `Get::Sessions` goes only to a window that sits at this computer, not to a phone, a guest
or a command. It reads the first 64 KiB and the last 16 KiB of each log (`crates/nova-host/src/bring.rs`, `glance`) and keeps what it
found in memory, by size and time of the file. Where a first line is longer, it reads on until it knows which session it is, 8 MiB
at most. Links are not followed. Helpers that an agent started are left out. What is larger than 200 MB, unzipped, does not come,
and the list says how many those are.

**The word is Import.** "Import sessions" stands in the menu of the list, in an empty list, in "Set up this computer", in the
settings under "Sessions" and in the search. Before one imports the sheet says that each goes on with its agent and its whole talk at
the next message, and how many of those that are ticked can only be read.

**One line at the foot of the list, until it was used.** Once at its start the window asks with `Get::SessionsThere` whether other
programs left sessions here and none was ever imported. That goes by the names of the files alone: no log is opened, and what the
programs wrote down for Nova itself does not count. The first import takes the line away, and so does its cross, for good.

**What comes is what was chosen.** `Act::Bring` names the session, its folder and its size, never a path. When one of these is
another one by now, that session does not come and says why, and the others still do.

**Read first, then written in parts.** The log is read before the store is held. A long one is written down in parts, at a place
that nobody sees (`Write::begin_old`, `put_old`). One short step gives all of it to the new session (`take_old`). An engine that ends
in the middle leaves a rest that the next one clears away. Where a full disk stopped it, the rest goes as soon as there is room.

**Both sides of the talk, and of the work only what it was.** Of a command its program, and for a short list of programs the first plain
word: "git commit" (`crates/nova-agents/src/transcript.rs`, `DO_MANY`). Of an address its host. No arguments, no output, no pictures.
Lines that Nova does not know are counted in the session.

**Of the person only what they wrote.** These programs put more into the place of the person's words: a command that was run with
"!" and all that it gave back, the open files of an editor, their own notes to the model. A key can be in there. So a message that
begins with a tag does not come, also with a tag that nobody here knows, and within a message such a part goes (`transcript.rs`,
`own`). Whoever began a message with a piece of a page misses it here: rather one line too few than one key too many.

**No message is longer than a window can hold.** One that was written in pieces ends after 2 MiB and says so.

**It is text from outside.** For each agent that reads it, it is marked so (`foreign.rs`), and it is not taken for what the
person said in Nova.

**It goes on in a copy.** `talks.resume` holds `fork:<original>` until the program names a copy: Claude Code with
`--fork-session`, Codex with `thread/fork`. No name, or that of the original, is no copy: nothing is sent, and the person chooses
"Try again", "Tell it all again" or "Leave it". OMP and Grok Build can be read and not gone on with. Antigravity, Devin and
OpenCode have nothing to bring yet, and the list says that.

**Coming over is a use.** However old it is, it is not put away as unused right after.

**One that was deleted in Nova can come again.** Its id is made from the program, the session and a number, and the number is the
first that is not deleted here.

**An agent asks, the person chooses.** The tool `bring` reads nothing. It asks a question, whose yes opens the list with the agent's
words in the search. The agent then hears which sessions came and may read them. A phone says where one chooses.

**What did not come stays said.** The window shows it, each with its reason, when nothing else is open, until the person
closes it (`window/src/left/bring.rs`). It is gone when the window of Nova is closed before that.
