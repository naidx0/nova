---------------------------- MODULE ProviderFallback ----------------------------
(* One user turn of crates/seq-providers/src/failover.rs drive_inner over      *)
(* crates/core/src/failover.rs. Candidates are agent kinds (Candidate.agent), *)
(* so a second account of a provider is never one.                            *)
(* Answer: turn() ends End::Finished. EndTurn: turn() ends End::Limit with a   *)
(*   Why (limit, rate limit or crash) and session.close() runs.               *)
(* OpenNext: open_next() over pick_next(); an open or a prompt may fail.      *)
(* GiveUp: Next::None with no pause, the AgentEvent::Error the user sees.     *)
(* Pause: pause(). Resume: pause() ending in Pause::Open, by "Switch now" or  *)
(*   the reset; drive_inner then starts a new round (tried = vec![to]).       *)
(* Stop: stop_requested() wins at any point.                                  *)
EXTENDS Naturals, FiniteSets

CONSTANTS Providers, Start, MaxPauses

ASSUME Start \in Providers /\ MaxPauses \in 0..2

Final == {"answered", "error", "stopped"}

VARIABLES cands, agent, phase, sessionOpen, tried, limited, failed, hasReset, paused, pauses,
          switches, errorShown, revisit
vars == <<cands, agent, phase, sessionOpen, tried, limited, failed, hasReset, paused, pauses,
          switches, errorShown, revisit>>

Init ==
    /\ cands \in SUBSET (Providers \ {Start})
    /\ agent = Start
    /\ phase = "running"
    /\ sessionOpen = TRUE
    /\ tried = {Start}
    /\ limited = {}
    /\ failed = {}
    /\ hasReset = FALSE
    /\ paused = FALSE
    /\ pauses = 0
    /\ switches = {}
    /\ errorShown = FALSE
    /\ revisit = FALSE

PickNext == {c \in cands : c # agent /\ c \notin tried}

Answer ==
    /\ phase = "running"
    /\ phase' = "answered"
    /\ UNCHANGED <<cands, agent, sessionOpen, tried, limited, failed, hasReset, paused, pauses,
                   switches, errorShown, revisit>>

EndTurn(why, reset) ==
    /\ phase = "running"
    /\ reset => why # "crash"
    /\ phase' = "ended"
    /\ sessionOpen' = FALSE
    /\ limited' = IF why = "crash" THEN limited ELSE limited \cup {agent}
    /\ failed' = failed \cup {agent}
    /\ hasReset' = (hasReset \/ reset)
    /\ paused' = FALSE
    /\ UNCHANGED <<cands, agent, tried, pauses, switches, errorShown, revisit>>

Open(c, ok) ==
    /\ revisit' = (revisit \/ c \in failed)
    /\ IF ok
          THEN /\ switches' = IF c # agent THEN switches \cup {[from |-> agent, to |-> c, open |-> sessionOpen]} ELSE switches
               /\ agent' = c
               /\ phase' = "running"
               /\ sessionOpen' = TRUE
               /\ failed' = failed
          ELSE /\ failed' = failed \cup {c}
               /\ UNCHANGED <<switches, agent, phase, sessionOpen>>

OpenNext(c, ok) ==
    /\ phase = "ended"
    /\ c \in PickNext
    /\ tried' = tried \cup {c}
    /\ Open(c, ok)
    /\ UNCHANGED <<cands, limited, hasReset, paused, pauses, errorShown>>

NothingLeft == phase = "ended" /\ PickNext = {}

Pause ==
    /\ NothingLeft
    /\ hasReset /\ ~paused /\ pauses < MaxPauses
    /\ phase' = "paused"
    /\ paused' = TRUE
    /\ pauses' = pauses + 1
    /\ UNCHANGED <<cands, agent, sessionOpen, tried, limited, failed, hasReset, switches, errorShown, revisit>>

Resume(c, switchNow) ==
    /\ phase = "paused"
    /\ IF switchNow THEN c \in cands /\ c # agent /\ c \notin limited ELSE c \in cands \cup {Start}
    /\ revisit' = (revisit \/ (switchNow /\ c \in failed))
    /\ switches' = IF c # agent THEN switches \cup {[from |-> agent, to |-> c, open |-> sessionOpen]} ELSE switches
    /\ agent' = c
    /\ phase' = "running"
    /\ sessionOpen' = TRUE
    /\ tried' = {c}
    /\ limited' = {}
    /\ failed' = {}
    /\ hasReset' = FALSE
    /\ UNCHANGED <<cands, paused, pauses, errorShown>>

GiveUp ==
    /\ \/ NothingLeft /\ ~(hasReset /\ ~paused /\ pauses < MaxPauses)
       \/ phase = "paused"
    /\ phase' = "error"
    /\ errorShown' = TRUE
    /\ UNCHANGED <<cands, agent, sessionOpen, tried, limited, failed, hasReset, paused, pauses, switches, revisit>>

Stop ==
    /\ phase \notin Final
    /\ phase' = "stopped"
    /\ sessionOpen' = FALSE
    /\ UNCHANGED <<cands, agent, tried, limited, failed, hasReset, paused, pauses, switches, errorShown, revisit>>

Next ==
    \/ Answer \/ Pause \/ GiveUp \/ Stop
    \/ \E why \in {"limit", "rateLimit", "crash"}, reset \in BOOLEAN : EndTurn(why, reset)
    \/ \E c \in Providers, ok \in BOOLEAN : OpenNext(c, ok) \/ Resume(c, ok)

Spec == Init /\ [][Next]_vars /\ WF_vars(GiveUp) /\ WF_vars(Pause)

SwitchOnlyAtTurnEnd == \A s \in switches : ~s.open

SwitchOnlyAcrossProviders == \A s \in switches : s.from # s.to

NoRevisitInOneTurn == ~revisit

EndsVisibly == phase = "error" => errorShown

EmptyGraphEndsInError == (cands = {} /\ phase = "ended" /\ ~hasReset) ~> (phase \in {"error", "stopped"})
=============================================================================
