---------------------------- MODULE SlotLifecycle ----------------------------
(* Slots over the ticket line in crates/core/src/tickets.rs. The store has no  *)
(* status "red". Strings below are Status::as_str.                             *)
(* Claim: a free slot, under Cap, takes a queued ticket or a building ticket   *)
(*   whose slot was released. Planning is optional and left out.               *)
(* Finish: building to checking. The slot stays for the post-build walk:       *)
(*   checking, then gates, then review (factory-flow.py board_report).         *)
(* Fail: decide(Fail) from checking, gates or review. rounds+1 >= MaxRounds    *)
(*   (MAX_FAILED_ROUNDS) goes to needs-person; otherwise back to building with *)
(*   the slot released. Claim takes a slot again to keep building.             *)
(* Land: review to done, only when onMain (refuse_done_off_main: the commit is *)
(*   an ancestor of main or master). The slot is released. A git error is not  *)
(*   a transition; the move fails closed.                                      *)
(* Resume: needs-person to queued, and the failed-round count back to 0. The   *)
(*   table also allows planning and building; this model takes queued.         *)
(* Reopen: hygiene_move done to checking, retries 0. repoKnown means `seqd     *)
(*   ticket hygiene` was given --repo. It is enabled for a done ticket once    *)
(*   CommitDrift has taken the commit off main, including when repoKnown is    *)
(*   TRUE. Without --repo the command refuses when any ticket is done. A git   *)
(*   error fails plan_hygiene through `?`. It is not a transition, and there   *)
(*   is no unwrap_or(false).                                                    *)
(* Cap is the heavy pool (VERIFY_SLOTS default 2). Light-slot borrow and       *)
(*   batch.mjs MAX_JOBS = 3 are outside this model. Ticket code does not hold  *)
(*   the slots; scripts/verify.mjs and scripts/batch.mjs do.                   *)
EXTENDS Naturals, FiniteSets

CONSTANTS Tickets, Slots, Cap, MaxRounds, None

ASSUME Cap \in 1..Cardinality(Slots) /\ MaxRounds \in 1..3

States == {"queued", "building", "checking", "gates", "review", "done", "needs-person"}

\* A once-done ticket may sit on this line. Queued is only Resume (see handed).
OpenLine == {"checking", "gates", "review", "done", "building", "needs-person"}

VARIABLES status, holder, rounds, everLanded, onMain, repoKnown, handed
vars == <<status, holder, rounds, everLanded, onMain, repoKnown, handed>>

Busy == {s \in Slots : holder[s] # None}
Holds(t) == \E s \in Slots : holder[s] = t
Free(t) == [s \in Slots |-> IF holder[s] = t THEN None ELSE holder[s]]

Init ==
    /\ status = [t \in Tickets |-> "queued"]
    /\ holder = [s \in Slots |-> None]
    /\ rounds = [t \in Tickets |-> 0]
    /\ everLanded = {}
    /\ onMain = [t \in Tickets |-> FALSE]
    /\ \/ repoKnown = TRUE
       \/ repoKnown = FALSE
    /\ handed = {}

Claim(t, s) ==
    /\ ~Holds(t)
    /\ holder[s] = None
    /\ Cardinality(Busy) < Cap
    /\ status[t] \in {"queued", "building"}
    /\ status' = [status EXCEPT ![t] = "building"]
    /\ holder' = [holder EXCEPT ![s] = t]
    /\ handed' = handed \ {t}
    /\ UNCHANGED <<rounds, everLanded, onMain, repoKnown>>

Finish(t) ==
    /\ status[t] = "building"
    /\ Holds(t)
    /\ status' = [status EXCEPT ![t] = "checking"]
    /\ UNCHANGED <<holder, rounds, everLanded, onMain, repoKnown, handed>>

\* One stage of the post-build walk. Hygiene's reopen holds no slot; a builder
\* still in checking, gates or review does. The walk changes neither.
Advance(t) ==
    /\ \/ /\ status[t] = "checking"
          /\ status' = [status EXCEPT ![t] = "gates"]
       \/ /\ status[t] = "gates"
          /\ status' = [status EXCEPT ![t] = "review"]
    /\ UNCHANGED <<holder, rounds, everLanded, onMain, repoKnown, handed>>

Fail(t) ==
    /\ status[t] \in {"checking", "gates", "review"}
    /\ rounds' = [rounds EXCEPT ![t] = @ + 1]
    /\ status' = [status EXCEPT ![t] =
         IF rounds[t] + 1 >= MaxRounds THEN "needs-person" ELSE "building"]
    /\ holder' = Free(t)
    /\ UNCHANGED <<everLanded, onMain, repoKnown, handed>>

Land(t) ==
    /\ status[t] = "review"
    /\ onMain[t]
    /\ status' = [status EXCEPT ![t] = "done"]
    /\ holder' = Free(t)
    /\ everLanded' = everLanded \cup {t}
    /\ handed' = handed \ {t}
    /\ UNCHANGED <<rounds, onMain, repoKnown>>

Resume(t) ==
    /\ status[t] = "needs-person"
    /\ status' = [status EXCEPT ![t] = "queued"]
    /\ rounds' = [rounds EXCEPT ![t] = 0]
    /\ handed' = handed \cup {t}
    /\ UNCHANGED <<holder, everLanded, onMain, repoKnown>>

Reopen(t) ==
    /\ status[t] = "done"
    /\ repoKnown
    /\ ~onMain[t]
    /\ status' = [status EXCEPT ![t] = "checking"]
    /\ rounds' = [rounds EXCEPT ![t] = 0]
    /\ handed' = handed \ {t}
    /\ UNCHANGED <<holder, everLanded, onMain, repoKnown>>

\* Ancestry of the commit against main flips. A git error is not this step:
\* plan_hygiene and refuse_done_off_main fail the call through `?`.
CommitDrift(t) ==
    /\ onMain' = [onMain EXCEPT ![t] = ~@]
    /\ UNCHANGED <<status, holder, rounds, everLanded, repoKnown, handed>>

Next ==
    \E t \in Tickets :
        \/ \E s \in Slots : Claim(t, s)
        \/ Finish(t) \/ Advance(t) \/ Fail(t) \/ Land(t)
        \/ Resume(t) \/ Reopen(t) \/ CommitDrift(t)

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ status \in [Tickets -> States]
    /\ holder \in [Slots -> Tickets \cup {None}]
    /\ rounds \in [Tickets -> 0..MaxRounds]
    /\ everLanded \subseteq Tickets
    /\ onMain \in [Tickets -> BOOLEAN]
    /\ repoKnown \in BOOLEAN
    /\ handed \subseteq Tickets

OneTicketPerSlot ==
    \A s1, s2 \in Slots : s1 # s2 /\ holder[s1] # None => holder[s1] # holder[s2]

HeldOnlyWhileWorking ==
    \A s \in Slots : holder[s] # None =>
        status[holder[s]] \in {"building", "checking", "gates", "review"}

CapNeverExceeded == Cardinality(Busy) <= Cap

\* Reopen may leave a done ticket in checking, with the failed-round count
\* cleared. It is queued again only by Resume, which records `handed`.
LandedNeverRequeued ==
    \A t \in everLanded :
        /\ \/ status[t] \in OpenLine
           \/ (status[t] = "queued" /\ t \in handed /\ rounds[t] = 0 /\ ~Holds(t))
        /\ (status[t] = "checking" /\ ~Holds(t)) => rounds[t] = 0

\* needs-person holds nothing. RedFreesSlot also named "red", which is not a
\* ticket status. Fail releases the slot in the same step as the new status.
NeedsPersonFreesSlot ==
    \A t \in Tickets : status[t] = "needs-person" => ~Holds(t)

\* decide escalates at MAX_FAILED_ROUNDS and stops counting. Resume and Reopen
\* put the count back to 0, so a later failure starts a fresh pair of rounds.
AtCapIsPerson ==
    \A t \in Tickets : rounds[t] >= MaxRounds => status[t] = "needs-person"

\* Hygiene with no --repo does not move a done ticket. The CLI refuses the
\* command when any ticket is done, before plan_hygiene.
HygieneNeedsRepo ==
    ~repoKnown => \A t \in everLanded : status[t] = "done"
=============================================================================
