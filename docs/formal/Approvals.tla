------------------------------- MODULE Approvals -------------------------------
(* One run of ApprovalHub::request_why (crates/core/src/approval.rs) and the  *)
(* ceiling on its mode. Ranks match Mode::rank: Ask 0, Edits 1, Auto 2,       *)
(* Skip 3. Effective is profiles::effective_mode: the lower rank wins.         *)
(*                                                                            *)
(* SetMode: ApprovalHub::set_mode. The chat default, and an attended run's    *)
(*   mode only. SetAttended: set_run_mode. SetPeer: set_run_peer.             *)
(*   SetDevice: set_run_device. SetUnattended: set_run_unattended (Ask).      *)
(*   SetDeclining: set_run_declining. SetHeld: set_run_held_with_mode.        *)
(*   SetCeiling: set_run_ceiling. A run with no policy that gains a ceiling   *)
(*   is seated Attended at the chat's mode, then capped.                      *)
(*                                                                            *)
(* Request is request_why. It does not read the mode. The call is the branch  *)
(* after only_reads has returned, not the old policy matrix:                  *)
(*   ordinary     only_reads returned None; not a question; not computer;     *)
(*                not mcp__seq__team; not harness_asks_owner.                  *)
(*   destructive  Bash rm. only_reads refuses it on a read-only run (a        *)
(*                Pilot, a plan turn, or a non-coding thread). Otherwise it    *)
(*                is approval_hub_skip_generated_destructive_commands_run_     *)
(*                without_asking: an attended run allows it with no card,     *)
(*                Skip included.                                               *)
(*   blocked      any other call only_reads refuses.                          *)
(*   computer     computer-use, and only_reads returned None. A read-only      *)
(*                Pilot's computer refusal is blocked, not this call.         *)
(*   vendor       AskUserQuestion, request_user_input, elicitation            *)
(*                (asks::VENDOR_ASK_TOOLS).                                    *)
(*   planExit     ExitPlanMode (PLAN_EXIT).                                    *)
(*   team         mcp__seq__team, after only_reads returned None.             *)
(*   harness      harness_asks_owner, after only_reads returned None.         *)
(*   pilotSend    ApprovalHub::pilot_ask: a Pilot's connector call its        *)
(*                profile says asks every time                                *)
(*                (connectors::pilot_tool_requires_approval). Full autonomy   *)
(*                (on its own, or an effective Skip) judges it as ordinary;   *)
(*                else Unattended is denied, Declining is denied, every other *)
(*                seat cards. A read-only run denies it (a send is a write).  *)
(*                SetOwnRun is set_run_on_its_own / clear_run_on_its_own.     *)
(*                                                                            *)
(* Decide is the order in request_why: no policy denies; computer denies off  *)
(* Attended and Device; a read-only run denies blocked and destructive; a     *)
(* vendor ask or ExitPlanMode denies for Unattended and Declining and         *)
(* otherwise cards (Held cards; mode is not consulted); anything else allows  *)
(* on every seat but Peer; Peer cards except team and harness.                *)
(*                                                                            *)
(* Respond is ApprovalHub::respond. Close is detach: pending cards are denied *)
(* in the same step open becomes false, so Respond never sees a pending card  *)
(* on a closed run. LateAnswerDropped is that fact about these actions. The   *)
(* lock shared with expire_pending is not this spec. Asks are serialized      *)
(* (no pending card, and at most MaxAsks) as a bound.                         *)
(*                                                                            *)
(* Left out: ask_person, request_tools, Always-allow rules, and the tool      *)
(* tables inside only_reads. RemotePilot is not this module. While the run    *)
(* is unseated, seat is not read; Init ranges over it so the deny is checked  *)
(* for every value.                                                           *)
(*                                                                            *)
(* Snapshot is a TLC constraint, not a behavior limit of the hub. SetMode,    *)
(* the seat setters, SetCeiling and SetReadsOnly do not read asks, cards or   *)
(* last, so every mode, seat and ceiling they can reach after a request is    *)
(* already reachable before one. No checked sentence relates last's snapshot  *)
(* to a later value of those fields. After a request they stay at the         *)
(* snapshot until Close (~open is admitted, so a pending card is still denied *)
(* in that step and Respond can still set late). A second request still runs. *)
EXTENDS Naturals, Sequences

CONSTANTS MaxAsks

Modes == {"Ask", "Edits", "Auto", "Skip"}
Seats == {"Attended", "Device", "Unattended", "Declining", "Peer", "Held"}
Calls == {"ordinary", "destructive", "blocked", "computer", "vendor", "planExit", "team", "harness",
          "pilotSend"}
BelowSkip == {"Ask", "Edits", "Auto"}

Rank(m) ==
    CASE m = "Ask" -> 0 [] m = "Edits" -> 1 [] m = "Auto" -> 2 [] m = "Skip" -> 3

Effective(m, c) ==
    IF c = "none" THEN m
    ELSE IF Rank(c) < Rank(m) THEN c
    ELSE m

Question(call) == call \in {"vendor", "planExit"}
Friend(seat, call) == seat = "Peer" /\ call \notin {"team", "harness"}

FullAuto(m, own) == m = "Skip" \/ own

Decide(isSeated, which, reads, call, m, own) ==
    IF ~isSeated THEN "deny"
    ELSE IF call = "pilotSend" /\ reads THEN "deny"
    ELSE IF call = "pilotSend" /\ ~FullAuto(m, own) THEN
        IF which \in {"Unattended", "Declining"} THEN "deny" ELSE "card"
    ELSE IF call = "computer" /\ which \notin {"Attended", "Device"} THEN "deny"
    ELSE IF ~Question(call) /\ reads /\ call \in {"blocked", "destructive"} THEN "deny"
    ELSE IF Question(call) /\ which \in {"Unattended", "Declining"} THEN "deny"
    ELSE IF ~Question(call) /\ ~Friend(which, call) THEN "allow"
    ELSE "card"

VARIABLES hubMode, mode, ceiling, open, seated, seat, readsOnly, ownRun, asks, cards, last, late
vars == <<hubMode, mode, ceiling, open, seated, seat, readsOnly, ownRun, asks, cards, last, late>>

Init ==
    /\ hubMode \in Modes
    /\ mode = hubMode
    /\ ceiling = "none"
    /\ open = TRUE
    /\ seated = FALSE
    /\ seat \in Seats
    /\ readsOnly = FALSE
    /\ ownRun = FALSE
    /\ asks = 0
    /\ cards = <<>>
    /\ last = [mode |-> "none", ceiling |-> "none", seat |-> "none", seated |-> FALSE,
               readsOnly |-> FALSE, ownRun |-> FALSE, call |-> "none", out |-> "none"]
    /\ late = FALSE

Pending == {i \in DOMAIN cards : cards[i].state = "pending"}
Requested == last.out # "none"

SetMode(m) ==
    /\ hubMode' = m
    /\ mode' = IF open /\ seated /\ seat = "Attended" THEN Effective(m, ceiling) ELSE mode
    /\ hubMode # m \/ mode' # mode
    /\ UNCHANGED <<ceiling, open, seated, seat, readsOnly, ownRun, asks, cards, last, late>>

SeatAt(s, m) ==
    /\ open
    /\ seat' = s
    /\ seated' = TRUE
    /\ mode' = Effective(m, ceiling)
    /\ ~seated \/ seat # s \/ mode # mode'
    /\ UNCHANGED <<hubMode, ceiling, open, readsOnly, ownRun, asks, cards, last, late>>

SetAttended(m) == SeatAt("Attended", m)
SetPeer(m) == SeatAt("Peer", m)
SetDevice(m) == SeatAt("Device", m)
SetDeclining(m) == SeatAt("Declining", m)
SetHeld(m) == SeatAt("Held", m)

SetUnattended ==
    /\ open
    /\ seat' = "Unattended"
    /\ seated' = TRUE
    /\ mode' = Effective("Ask", ceiling)
    /\ ~seated \/ seat # "Unattended" \/ mode # mode'
    /\ UNCHANGED <<hubMode, ceiling, open, readsOnly, ownRun, asks, cards, last, late>>

SetCeiling(c) ==
    /\ open
    /\ LET next == Effective(c, ceiling)
           base == IF seated THEN mode ELSE hubMode
       IN /\ ceiling' = next
          /\ mode' = Effective(base, next)
          /\ seated' = TRUE
          /\ seat' = IF seated THEN seat ELSE "Attended"
          /\ ceiling # next \/ mode # mode' \/ ~seated
    /\ UNCHANGED <<hubMode, open, readsOnly, ownRun, asks, cards, last, late>>

SetReadsOnly(b) ==
    /\ open
    /\ readsOnly # b
    /\ readsOnly' = b
    /\ UNCHANGED <<hubMode, mode, ceiling, open, seated, seat, ownRun, asks, cards, last, late>>

SetOwnRun(b) ==
    /\ open
    /\ ownRun # b
    /\ ownRun' = b
    /\ UNCHANGED <<hubMode, mode, ceiling, open, seated, seat, readsOnly, asks, cards, last, late>>

Request(call) ==
    /\ open
    /\ Pending = {}
    /\ asks < MaxAsks
    /\ LET out == Decide(seated, seat, readsOnly, call, mode, ownRun)
       IN /\ last' = [mode |-> mode, ceiling |-> ceiling, seat |-> seat, seated |-> seated,
                      readsOnly |-> readsOnly, ownRun |-> ownRun, call |-> call, out |-> out]
          /\ asks' = asks + 1
          /\ IF out = "card"
             THEN cards' = Append(cards, [state |-> "pending"])
             ELSE UNCHANGED cards
    /\ UNCHANGED <<hubMode, mode, ceiling, open, seated, seat, readsOnly, ownRun, late>>

Respond(i, yes) ==
    /\ i \in DOMAIN cards
    /\ cards[i].state = "pending"
    /\ cards' = [cards EXCEPT ![i].state = IF yes THEN "allowed" ELSE "denied"]
    \* Reachable only while open: Close clears a pending card in the same step.
    /\ late' = late \/ ~open
    /\ UNCHANGED <<hubMode, mode, ceiling, open, seated, seat, readsOnly, ownRun, asks, last>>

Close ==
    /\ open
    /\ open' = FALSE
    /\ seated' = FALSE
    /\ cards' = [i \in DOMAIN cards |->
         IF cards[i].state = "pending" THEN [cards[i] EXCEPT !.state = "denied"]
         ELSE cards[i]]
    /\ UNCHANGED <<hubMode, mode, ceiling, seat, readsOnly, ownRun, asks, last, late>>

Next ==
    \/ \E m \in Modes : SetMode(m) \/ SetAttended(m) \/ SetPeer(m) \/ SetDevice(m)
         \/ SetDeclining(m) \/ SetHeld(m) \/ SetCeiling(m)
    \/ SetUnattended
    \/ \E b \in BOOLEAN : SetReadsOnly(b) \/ SetOwnRun(b)
    \/ \E call \in Calls : Request(call)
    \/ \E i \in 1..MaxAsks, yes \in BOOLEAN : Respond(i, yes)
    \/ Close

Spec == Init /\ [][Next]_vars

TypeOK ==
    /\ hubMode \in Modes
    /\ mode \in Modes
    /\ ceiling \in Modes \cup {"none"}
    /\ open \in BOOLEAN
    /\ seated \in BOOLEAN
    /\ seat \in Seats
    /\ readsOnly \in BOOLEAN
    /\ ownRun \in BOOLEAN
    /\ asks \in 0..MaxAsks
    /\ Len(cards) <= asks
    /\ \A i \in DOMAIN cards : cards[i].state \in {"pending", "allowed", "denied"}
    /\ last.mode \in Modes \cup {"none"}
    /\ last.ceiling \in Modes \cup {"none"}
    /\ last.seat \in Seats \cup {"none"}
    /\ last.seated \in BOOLEAN
    /\ last.readsOnly \in BOOLEAN
    /\ last.ownRun \in BOOLEAN
    /\ last.call \in Calls \cup {"none"}
    /\ last.out \in {"deny", "allow", "card", "none"}
    /\ late \in BOOLEAN

\* Open, a ceiling below Skip (Ask, Edits or Auto) keeps the run out of Skip.
\* The second conjunct is the mode recorded at the request, which Request does
\* not itself consult.
AutoNeverEscalatesToSkip ==
    /\ open /\ ceiling \in BelowSkip => mode # "Skip"
    /\ Requested /\ last.ceiling \in BelowSkip => last.mode # "Skip"

CappedRunJudgedUnderCeiling ==
    ceiling # "none" /\ open => Rank(mode) <= Rank(ceiling)

\* Close denies every pending card in the step that sets open false, and
\* Respond sets late only from a state that still has one pending. No such
\* state is reachable, so ~late is a property of these actions. Rust detach
\* and respond share a lock with expire_pending; that interleaving is not here.
LateAnswerDropped == ~late

RequestFollowsDecide ==
    ~Requested \/ last.out = Decide(last.seated, last.seat, last.readsOnly, last.call, last.mode,
                                    last.ownRun)

UnseatedDenies ==
    Requested /\ ~last.seated => last.out = "deny"

ComputerOffOwnSeatDenies ==
    Requested /\ last.seated /\ last.call = "computer" /\ last.seat \notin {"Attended", "Device"}
    => last.out = "deny"

\* `computer` is computer-use after only_reads returned None. A read-only Pilot
\* refuses computer as `blocked`, which ReadsOnlyDenies covers.
ComputerOnOwnSeatAllows ==
    Requested /\ last.seated /\ last.call = "computer" /\ last.seat \in {"Attended", "Device"}
    => last.out = "allow"

ReadsOnlyDenies ==
    Requested /\ last.seated /\ last.readsOnly /\ last.call \in {"blocked", "destructive"}
    => last.out = "deny"

QuestionIsACard ==
    Requested /\ last.seated /\ Question(last.call) /\ last.seat \notin {"Unattended", "Declining"}
    => last.out = "card"

NobodyDeniesQuestion ==
    Requested /\ last.seated /\ Question(last.call) /\ last.seat \in {"Unattended", "Declining"}
    => last.out = "deny"

OwnRunAllows ==
    Requested /\ last.seated /\ last.seat # "Peer" /\ ~Question(last.call) /\ last.call # "computer"
    /\ ~(last.readsOnly /\ last.call \in {"blocked", "destructive", "pilotSend"})
    /\ (last.call = "pilotSend" => FullAuto(last.mode, last.ownRun))
    => last.out = "allow"

\* Item 9: a Pilot's must-ask call never runs unasked below full autonomy, and a
\* run nobody can answer never runs it.
PilotSendNeverRunsUnasked ==
    Requested /\ last.call = "pilotSend" /\ ~FullAuto(last.mode, last.ownRun)
    => last.out # "allow"

PilotSendCardsWhenSomeoneCanAnswer ==
    Requested /\ last.seated /\ ~last.readsOnly /\ last.call = "pilotSend"
    /\ ~FullAuto(last.mode, last.ownRun) /\ last.seat \notin {"Unattended", "Declining"}
    => last.out = "card"

DestructiveAllowsWithoutCard ==
    Requested /\ last.seated /\ last.seat = "Attended" /\ ~last.readsOnly /\ last.call = "destructive"
    => last.out = "allow"

PeerCards ==
    Requested /\ last.seated /\ last.seat = "Peer" /\ ~Question(last.call)
    /\ last.call \notin {"team", "harness", "computer"}
    /\ ~(last.readsOnly /\ last.call \in {"blocked", "destructive", "pilotSend"})
    => last.out = "card"

PeerExceptionAllows ==
    Requested /\ last.seated /\ last.seat = "Peer" /\ last.call \in {"team", "harness"}
    => last.out = "allow"

Snapshot ==
    \/ asks = 0
    \/ ~open
    \/ /\ mode = last.mode
       /\ ceiling = last.ceiling
       /\ seat = last.seat
       /\ seated = last.seated
       /\ readsOnly = last.readsOnly
       /\ ownRun = last.ownRun
=============================================================================
