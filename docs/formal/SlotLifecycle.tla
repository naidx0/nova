---------------------------- MODULE SlotLifecycle ----------------------------
(* Factory builder slots over the ticket line of crates/core/src/tickets.rs.   *)
(* Claim: decide(Queued|Building, Move Building), a builder takes a free slot. *)
(* Finish: decide(Building, Move Checking), the builder's diff goes to the gate.*)
(* GateRed: Store::fail_ticket, Return to building or Escalate at             *)
(*   MAX_FAILED_ROUNDS; the builder's slot is released (T169B).                *)
(* Land: scripts/factory-flow.py land() then board_report moves to done.       *)
(* Resume: decide(NeedsPerson, Move Queued), rounds start again at 0.          *)
(* Reopen: factory::plan_hygiene, done to checking when the commit is not     *)
(*   proven on main; RepoKnown FALSE is `seqd ticket hygiene` without --repo   *)
(*   or a git error (commit_on_main(..).unwrap_or(false)).                     *)
(* No Rust code holds slots or the cap: they live in the orchestrator and in  *)
(* the heavy-slot folders of scripts/batch.mjs, so this is the rule to hold.   *)
EXTENDS Naturals, FiniteSets

CONSTANTS Tickets, Slots, Cap, MaxRounds, RepoKnown, None

ASSUME Cap \in 1..Cardinality(Slots) /\ MaxRounds \in 1..3 /\ RepoKnown \in BOOLEAN

States == {"queued", "building", "checking", "red", "landed", "needsPerson"}

VARIABLES status, holder, rounds, everLanded
vars == <<status, holder, rounds, everLanded>>

Busy == {s \in Slots : holder[s] # None}
Holds(t) == \E s \in Slots : holder[s] = t
Free(t) == [s \in Slots |-> IF holder[s] = t THEN None ELSE holder[s]]

Init ==
    /\ status = [t \in Tickets |-> "queued"]
    /\ holder = [s \in Slots |-> None]
    /\ rounds = [t \in Tickets |-> 0]
    /\ everLanded = {}

Claim(t, s) ==
    /\ status[t] \in {"queued", "red"}
    /\ holder[s] = None
    /\ Cardinality(Busy) < Cap
    /\ status' = [status EXCEPT ![t] = "building"]
    /\ holder' = [holder EXCEPT ![s] = t]
    /\ UNCHANGED <<rounds, everLanded>>

Finish(t) ==
    /\ status[t] = "building"
    /\ status' = [status EXCEPT ![t] = "checking"]
    /\ UNCHANGED <<holder, rounds, everLanded>>

GateRed(t) ==
    /\ status[t] = "checking"
    /\ rounds' = [rounds EXCEPT ![t] = @ + 1]
    /\ status' = [status EXCEPT ![t] = IF rounds[t] + 1 >= MaxRounds THEN "needsPerson" ELSE "red"]
    /\ holder' = Free(t)
    /\ UNCHANGED everLanded

Land(t) ==
    /\ status[t] = "checking"
    /\ status' = [status EXCEPT ![t] = "landed"]
    /\ holder' = Free(t)
    /\ everLanded' = everLanded \cup {t}
    /\ UNCHANGED rounds

Resume(t) ==
    /\ status[t] = "needsPerson"
    /\ status' = [status EXCEPT ![t] = "queued"]
    /\ rounds' = [rounds EXCEPT ![t] = 0]
    /\ UNCHANGED <<holder, everLanded>>

Reopen(t) ==
    /\ status[t] = "landed"
    /\ ~RepoKnown
    /\ status' = [status EXCEPT ![t] = "checking"]
    /\ UNCHANGED <<holder, rounds, everLanded>>

Next ==
    \E t \in Tickets :
        \/ \E s \in Slots : Claim(t, s)
        \/ Finish(t) \/ GateRed(t) \/ Land(t) \/ Resume(t) \/ Reopen(t)

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ status \in [Tickets -> States]
    /\ holder \in [Slots -> Tickets \cup {None}]
    /\ rounds \in [Tickets -> 0..MaxRounds]

OneTicketPerSlot == \A s1, s2 \in Slots : s1 # s2 /\ holder[s1] # None => holder[s1] # holder[s2]

HeldOnlyWhileWorking == \A s \in Slots : holder[s] # None => status[holder[s]] \in {"building", "checking"}

CapNeverExceeded == Cardinality(Busy) <= Cap

LandedNeverRequeued == \A t \in everLanded : status[t] = "landed"

RedFreesSlot == \A t \in Tickets : status[t] \in {"red", "needsPerson"} => ~Holds(t)
=============================================================================
