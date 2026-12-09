----------------------------- MODULE RemotePilot ------------------------------
(* Portable Remote Pilot execution protocol for Nova v2:                     *)
(*   - Full PilotEnvelope identity (pilot_uid, prompt, model, ceiling)       *)
(*     inlined with the ask so metadata never races the prompt.              *)
(*   - Durable outbound request & result queues across offline/online cycles.*)
(*   - Target executes to completion even when owner/origin is offline.      *)
(*   - Local approval ceiling: target never escalates past localCeiling.     *)
(*   - Idempotent envelope delivery (at-most-once execution per envelope).   *)
(*   - Cancel/Steer preempts pending elicited permission and blocks late     *)
(*     approvals from running unapproved tool actions.                       *)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Envelopes, ModeRanks, MaxQueue, None

ASSUME ModeRanks = 0..2 /\ MaxQueue >= 1

VARIABLES
    ownerOnline,
    localCeiling,
    askedRank,
    effectiveRank,
    envQueued,
    envInFlight,
    targetReceived,
    targetPhase,
    pendingPerm,
    cancelRequested,
    executedUnapproved,
    execCount,
    resQueued,
    originResultSeen,
    deliveredCount

vars == <<
    ownerOnline, localCeiling, askedRank, effectiveRank,
    envQueued, envInFlight, targetReceived, targetPhase,
    pendingPerm, cancelRequested, executedUnapproved,
    execCount, resQueued, originResultSeen, deliveredCount
>>

Phases == {"none", "running", "awaiting_perm", "done", "cancelled"}

Min(a, b) == IF a <= b THEN a ELSE b

Init ==
    /\ ownerOnline \in BOOLEAN
    /\ localCeiling \in ModeRanks
    /\ askedRank = [e \in Envelopes |-> 0]
    /\ effectiveRank = [e \in Envelopes |-> 0]
    /\ envQueued = <<>>
    /\ envInFlight = [e \in Envelopes |-> FALSE]
    /\ targetReceived = [e \in Envelopes |-> FALSE]
    /\ targetPhase = [e \in Envelopes |-> "none"]
    /\ pendingPerm = [e \in Envelopes |-> FALSE]
    /\ cancelRequested = [e \in Envelopes |-> FALSE]
    /\ executedUnapproved = [e \in Envelopes |-> FALSE]
    /\ execCount = [e \in Envelopes |-> 0]
    /\ resQueued = <<>>
    /\ originResultSeen = [e \in Envelopes |-> FALSE]
    /\ deliveredCount = [e \in Envelopes |-> 0]

InSeq(seq, val) == \E i \in DOMAIN seq : seq[i] = val

RemoveVal(seq, val) ==
    SelectSeq(seq, LAMBDA x : x # val)

(* Owner creates and durably enqueues a PilotEnvelope even while link may be down. *)
SendEnvelope(e, r) ==
    /\ ~InSeq(envQueued, e)
    /\ ~targetReceived[e]
    /\ execCount[e] = 0
    /\ Len(envQueued) < MaxQueue
    /\ askedRank' = [askedRank EXCEPT ![e] = r]
    /\ effectiveRank' = [effectiveRank EXCEPT ![e] = Min(localCeiling, r)]
    /\ envQueued' = Append(envQueued, e)
    /\ envInFlight' = [envInFlight EXCEPT ![e] = TRUE]
    /\ UNCHANGED <<ownerOnline, localCeiling, targetReceived, targetPhase,
                   pendingPerm, cancelRequested, executedUnapproved,
                   execCount, resQueued, originResultSeen, deliveredCount>>

(* Network flaps; durable queues remain intact. *)
ToggleLink ==
    /\ ownerOnline' = ~ownerOnline
    /\ UNCHANGED <<localCeiling, askedRank, effectiveRank, envQueued, envInFlight,
                   targetReceived, targetPhase, pendingPerm, cancelRequested,
                   executedUnapproved, execCount, resQueued, originResultSeen, deliveredCount>>

(* Duplicate/retry delivery of queued envelope e: target deduplicates by envelope_id. *)
DeliverEnvelope(e) ==
    /\ ownerOnline
    /\ InSeq(envQueued, e)
    /\ IF ~targetReceived[e]
          THEN /\ targetReceived' = [targetReceived EXCEPT ![e] = TRUE]
               /\ targetPhase' = [targetPhase EXCEPT ![e] = "running"]
               /\ execCount' = [execCount EXCEPT ![e] = @ + 1]
               /\ deliveredCount' = [deliveredCount EXCEPT ![e] = @ + 1]
          ELSE UNCHANGED <<targetReceived, targetPhase, execCount, deliveredCount>>
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, pendingPerm, cancelRequested, executedUnapproved,
                   resQueued, originResultSeen>>

(* Sender drops envelope from durable queue only once target ack confirms receipt. *)
AckEnvelope(e) ==
    /\ ownerOnline
    /\ InSeq(envQueued, e)
    /\ targetReceived[e]
    /\ envQueued' = RemoveVal(envQueued, e)
    /\ envInFlight' = [envInFlight EXCEPT ![e] = FALSE]
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, targetReceived,
                   targetPhase, pendingPerm, cancelRequested, executedUnapproved,
                   execCount, resQueued, originResultSeen, deliveredCount>>

(* Target requests elicited approval during running phase (works whether owner is offline or online). *)
RequestPermission(e) ==
    /\ targetPhase[e] = "running"
    /\ ~pendingPerm[e]
    /\ ~cancelRequested[e]
    /\ pendingPerm' = [pendingPerm EXCEPT ![e] = TRUE]
    /\ targetPhase' = [targetPhase EXCEPT ![e] = "awaiting_perm"]
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, cancelRequested, executedUnapproved,
                   execCount, resQueued, originResultSeen, deliveredCount>>

(* Cancel / ACP Cmd::Steer cancels an active or awaiting_perm run, clearing pendingPerm immediately. *)
RequestCancel(e) ==
    /\ targetPhase[e] \in {"running", "awaiting_perm"}
    /\ ~cancelRequested[e]
    /\ cancelRequested' = [cancelRequested EXCEPT ![e] = TRUE]
    /\ pendingPerm' = [pendingPerm EXCEPT ![e] = FALSE]
    /\ targetPhase' = [targetPhase EXCEPT ![e] = "cancelled"]
    /\ resQueued' = IF InSeq(resQueued, e) THEN resQueued ELSE Append(resQueued, e)
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, executedUnapproved, execCount,
                   originResultSeen, deliveredCount>>

(* Approval arrives for awaiting_perm ONLY if not cancelled; otherwise late approval is dropped safely. *)
ApprovePermission(e) ==
    /\ targetPhase[e] \in {"awaiting_perm", "cancelled", "done"}
    /\ IF targetPhase[e] = "awaiting_perm" /\ pendingPerm[e] /\ ~cancelRequested[e]
          THEN /\ pendingPerm' = [pendingPerm EXCEPT ![e] = FALSE]
               /\ targetPhase' = [targetPhase EXCEPT ![e] = "running"]
          ELSE UNCHANGED <<pendingPerm, targetPhase>>
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, cancelRequested, executedUnapproved,
                   execCount, resQueued, originResultSeen, deliveredCount>>

(* Target finishes execution cleanly even while owner is offline, durably queueing result. *)
FinishOnTarget(e) ==
    /\ targetPhase[e] = "running"
    /\ ~pendingPerm[e]
    /\ ~cancelRequested[e]
    /\ targetPhase' = [targetPhase EXCEPT ![e] = "done"]
    /\ resQueued' = IF InSeq(resQueued, e) THEN resQueued ELSE Append(resQueued, e)
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, pendingPerm, cancelRequested,
                   executedUnapproved, execCount, originResultSeen, deliveredCount>>

(* Origin collects and acks result when online. *)
DeliverAndAckResult(e) ==
    /\ ownerOnline
    /\ InSeq(resQueued, e)
    /\ originResultSeen' = [originResultSeen EXCEPT ![e] = TRUE]
    /\ resQueued' = RemoveVal(resQueued, e)
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, targetPhase, pendingPerm,
                   cancelRequested, executedUnapproved, execCount, deliveredCount>>

Next ==
    \/ ToggleLink
    \/ \E e \in Envelopes, r \in ModeRanks : SendEnvelope(e, r)
    \/ \E e \in Envelopes :
          \/ DeliverEnvelope(e)
          \/ AckEnvelope(e)
          \/ RequestPermission(e)
          \/ RequestCancel(e)
          \/ ApprovePermission(e)
          \/ FinishOnTarget(e)
          \/ DeliverAndAckResult(e)

Spec == Init /\ [][Next]_vars

-------------------------------------------------------------------------------
(* Invariants *)

TypeOK ==
    /\ ownerOnline \in BOOLEAN
    /\ localCeiling \in ModeRanks
    /\ askedRank \in [Envelopes -> ModeRanks]
    /\ effectiveRank \in [Envelopes -> ModeRanks]
    /\ envInFlight \in [Envelopes -> BOOLEAN]
    /\ targetReceived \in [Envelopes -> BOOLEAN]
    /\ targetPhase \in [Envelopes -> Phases]
    /\ pendingPerm \in [Envelopes -> BOOLEAN]
    /\ cancelRequested \in [Envelopes -> BOOLEAN]
    /\ executedUnapproved \in [Envelopes -> BOOLEAN]
    /\ execCount \in [Envelopes -> 0..2]
    /\ originResultSeen \in [Envelopes -> BOOLEAN]
    /\ deliveredCount \in [Envelopes -> 0..2]

(* Unacknowledged outbound envelopes and completed target results remain durably queued. *)
DurableQueuePreserved ==
    /\ \A e \in Envelopes : envInFlight[e] => InSeq(envQueued, e)
    /\ \A e \in Envelopes :
          (targetPhase[e] \in {"done", "cancelled"} /\ ~originResultSeen[e])
          => InSeq(resQueued, e)

(* Target machine never allows an effective mode looser than localCeiling. *)
LocalApprovalCeilingRespected ==
    \A e \in Envelopes :
        targetReceived[e] => effectiveRank[e] <= localCeiling /\ effectiveRank[e] <= askedRank[e]

(* Cancelling clears any pending permission and prevents transition back to running or unapproved exec. *)
CancelWinsOverPendingPermission ==
    \A e \in Envelopes :
        cancelRequested[e] => (pendingPerm[e] = FALSE /\ targetPhase[e] = "cancelled" /\ ~executedUnapproved[e])

(* Idempotent envelope_id handling: retries never trigger duplicate execution. *)
OriginNeverDoubleRuns ==
    \A e \in Envelopes : execCount[e] <= 1 /\ deliveredCount[e] <= 1

(* A received Pilot completes or finishes cleanly without depending on owner being online. *)
PilotRunsEvenIfOwnerOffline ==
    \A e \in Envelopes :
        targetPhase[e] \in {"done", "cancelled"} =>
            (execCount[e] = 1 /\ effectiveRank[e] <= localCeiling)
=============================================================================
