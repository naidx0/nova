------------------------------- MODULE Approvals -------------------------------
(* One attended run of crates/core/src/approval.rs, Ask, Auto and Skip.        *)
(* SetMode: ApprovalHub::set_mode. SetRunMode: ApprovalHub::set_run_mode.     *)
(* SetCeiling: ApprovalHub::set_run_ceiling (profiles::effective_mode).       *)
(* Request: ApprovalHub::request_why over policy(), computer_policy(),        *)
(*   request_connector() and the Skip push grant (skip_push_grant,            *)
(*   skip_hard_deny); a card is ask_with() putting the question out.           *)
(* Respond: ApprovalHub::respond. Close: ApprovalHub::detach, the turn ends.  *)
(* "Always allow" rules, unattended and peer runs are left out.               *)
EXTENDS Naturals, Sequences

CONSTANTS MaxAsks

Modes == {"Ask", "Auto", "Skip"}
Rank(m) == CASE m = "Ask" -> 0 [] m = "Auto" -> 1 [] m = "Skip" -> 2
Effective(m, c) == IF c # "none" /\ Rank(c) < Rank(m) THEN c ELSE m

Classes == {"Read", "Edit", "SafeTerm", "Term", "Web", "Destructive", "Control", "Connector"}
Kinds == {"push", "forcePush", "rm"}

Policy(m, c) ==
    IF c \in {"Destructive", "Control"} THEN "ask"
    ELSE IF c = "Read" THEN "allow"
    ELSE IF m = "Skip" THEN "allow"
    ELSE IF m = "Auto" /\ c \in {"Edit", "SafeTerm"} THEN "allow"
    ELSE "ask"

VARIABLES hubMode, mode, ceiling, open, cards, granted, seen, pushGrant, last, late
vars == <<hubMode, mode, ceiling, open, cards, granted, seen, pushGrant, last, late>>

Init ==
    /\ hubMode \in Modes
    /\ mode = hubMode
    /\ ceiling = "none"
    /\ open = TRUE
    /\ cards = <<>>
    /\ granted = FALSE
    /\ seen = FALSE
    /\ pushGrant = FALSE
    /\ last = [mode |-> "none", ceiling |-> "none", class |-> "none", kind |-> "none", out |-> "none"]
    /\ late = FALSE

Pending == {i \in DOMAIN cards : cards[i].state = "pending"}

SetMode(m) ==
    /\ hubMode' = m
    /\ mode' = IF open THEN Effective(m, ceiling) ELSE mode
    /\ UNCHANGED <<ceiling, open, cards, granted, seen, pushGrant, last, late>>

SetRunMode(m) ==
    /\ open
    /\ mode' = Effective(m, ceiling)
    /\ UNCHANGED <<hubMode, ceiling, open, cards, granted, seen, pushGrant, last, late>>

SetCeiling(c) ==
    /\ open
    /\ ceiling' = Effective(c, ceiling)
    /\ mode' = Effective(mode, Effective(c, ceiling))
    /\ UNCHANGED <<hubMode, open, cards, granted, seen, pushGrant, last, late>>

Silent(c, k) ==
    CASE c = "Control" -> granted /\ mode # "Ask"
      [] c = "Connector" -> seen /\ Policy(mode, c) = "allow"
      [] c = "Destructive" -> mode = "Skip" /\ k = "push" /\ pushGrant
      [] OTHER -> Policy(mode, c) = "allow"

Request(c, k) ==
    /\ open
    /\ Pending = {}
    /\ Len(cards) < MaxAsks
    /\ k = "none" <=> c # "Destructive"
    /\ IF Silent(c, k)
          THEN /\ last' = [mode |-> mode, ceiling |-> ceiling, class |-> c, kind |-> k, out |-> "allow"]
               /\ UNCHANGED cards
          ELSE /\ cards' = Append(cards, [mode |-> mode, class |-> c, kind |-> k, state |-> "pending"])
               /\ last' = [mode |-> mode, ceiling |-> ceiling, class |-> c, kind |-> k, out |-> "card"]
    /\ UNCHANGED <<hubMode, mode, ceiling, open, granted, seen, pushGrant, late>>

Respond(i, yes) ==
    /\ i \in DOMAIN cards
    /\ IF cards[i].state = "pending"
          THEN /\ cards' = [cards EXCEPT ![i].state = IF yes THEN "allowed" ELSE "denied"]
               /\ granted' = (granted \/ (cards[i].class = "Control" /\ yes))
               /\ seen' = (seen \/ (cards[i].class = "Connector" /\ yes))
               /\ pushGrant' = (pushGrant \/ (yes /\ cards[i].mode = "Skip" /\ cards[i].kind = "push"))
               /\ late' = (late \/ ~open)
          ELSE UNCHANGED <<cards, granted, seen, pushGrant, late>>
    /\ UNCHANGED <<hubMode, mode, ceiling, open, last>>

Close ==
    /\ open
    /\ open' = FALSE
    /\ cards' = [i \in DOMAIN cards |-> IF cards[i].state = "pending" THEN [cards[i] EXCEPT !.state = "denied"] ELSE cards[i]]
    /\ UNCHANGED <<hubMode, mode, ceiling, granted, seen, pushGrant, last, late>>

Next ==
    \/ \E m \in Modes : SetMode(m) \/ SetRunMode(m) \/ SetCeiling(m)
    \/ \E c \in Classes, k \in Kinds \cup {"none"} : Request(c, k)
    \/ \E i \in 1..MaxAsks, yes \in BOOLEAN : Respond(i, yes)
    \/ Close

Spec == Init /\ [][Next]_vars

AutoNeverEscalatesToSkip ==
    /\ open /\ ceiling \in {"Ask", "Auto"} => mode # "Skip"
    /\ last.ceiling \in {"Ask", "Auto"} => last.mode # "Skip"

CappedRunJudgedUnderCeiling == ceiling # "none" /\ open => Rank(mode) <= Rank(ceiling)

LateAnswerDropped == ~late

SkipCardsOnlyForStops == last.mode = "Skip" /\ last.out = "card" => last.class \in {"Destructive", "Control", "Connector"}

SkipDestructiveDeterministic ==
    last.mode = "Skip" /\ last.class = "Destructive" /\ last.out = "allow" => last.kind = "push"

SkipNoCard == last.mode = "Skip" => last.out # "card"
=============================================================================
