# Several copies, one goal

The person sends `Act::Swarm` to a fresh project thread. Its `SwarmGoal` names the work, picks (one per seat),
command, protected paths, direction, attempt budget, deadline and share of each plan. An optional second command
checks the winner once. The thread has no agent. Nova measures a starting copy there and starts ordinary helpers
with separate copies, subject to the same room and plan queue. Nobody waits for their answers.

The thread's `Thing.swarm` carries progress and the best score. Each member has `from`, `part` and `lane`.
The parent's items carry `Call.board` entries. A Part says who, what and how. A Claim reserves one idea for
five minutes. A Finding is one line with a number. An Attempt names its author, parent attempt, Git tree and
score or reason it was void. The current rows and history change together in Nova's store.

The only extra tool is `board`. Its description is exactly

> Read before each step. Set part and how, claim an idea, post a finding with a number, attempt to score, or take an attempt by number.

Empty arguments read. Part, how, claim and finding are strings, attempt is true, take is a positive integer.
The answer includes the best and the latest work of three neighbours in seat order, everyone through four.
Nova alone records scores. It checks the protected files before and after running the command, under the same
one-command limit as /goal. Take replaces only the caller's copy with a scored snapshot.

On a normal turn end Nova queues the next turn in the same session and gives it the best score, remaining
budget and new findings from neighbours when its place comes up. Two turns in a row with neither a scored
attempt nor a finding end that member, and a failure, a stop or an exhausted plan ends it at once.

A member that leaves loses its claim and any running check. The others continue.
Stop on the parent, the deadline or the last attempt ends the group and cancels outstanding checks.
Nova restores the best measured tree to the parent's copy for the usual Take over. The project stays untouched.
On engine death a reserved attempt still costs one and never gains a score. Committed rows survive. Queued
work follows normal recovery. Finishing can resume from the stored winner.

The board uses existing session rows and items so windows get history and live updates without a new feed.
The caller supplies the approved commands. The card, discovery and picture judging belong to later steps.
Plan share uses reported percentages as /goal does. Where a provider reports none, only the other caps apply.
