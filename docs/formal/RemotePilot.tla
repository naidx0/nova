----------------------------- MODULE RemotePilot ------------------------------
(* Portable remote Pilot execution for Nova v2.                                *)
(*                                                                            *)
(* An accepted envelope carries an abstract pilot uid (not None) and an       *)
(* asked rank, inlined together. None is this model's NONE: a send that       *)
(* offers it is refused and is not queued, delivered, or tooled.              *)
(*                                                                            *)
(* ModeRanks are 0 Ask, 1 Auto, 2 Skip. Higher is looser. effectiveRank is    *)
(* Min(localCeiling, askedRank) from the inlined ask. A side-channel rank,    *)
(* or None when that channel never arrives, is ignored. It does not rewrite   *)
(* the inlined ask and it does not fall through to Ask.                       *)
(*                                                                            *)
(* While a permission is pending, a guest may try to approve or to steer.     *)
(* Each attempt is recorded and changes nothing else: it does not clear the   *)
(* permission, resume the run, cancel it, or run a tool. Owner cancel still   *)
(* clears a pending permission. Owner approve is what resumes an Ask run.     *)
(* A tool write is a separate owner step, and at effective rank 0 only after  *)
(* that approve.                                                              *)
(*                                                                            *)
(* Bounds are in RemotePilot.cfg: 2 envelopes, queue length 2, ranks 0..2,    *)
(* one pilot uid. Not in this model: signatures, name, instructions, model    *)
(* id, memory, work folder, or a refinement to the Rust runner.               *)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS Envelopes, ModeRanks, MaxQueue, None, PilotIds

ASSUME ModeRanks = 0..2 /\ MaxQueue >= 1
ASSUME None \notin PilotIds /\ Cardinality(PilotIds) = 1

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
    deliveredCount,
    pilotId,
    toolRan,
    toolBy,
    guestApproveDenied,
    guestSteerDenied,
    ownerApproved,
    raceSeen,
    strippedRefused

vars == <<
    ownerOnline, localCeiling, askedRank, effectiveRank,
    envQueued, envInFlight, targetReceived, targetPhase,
    pendingPerm, cancelRequested, executedUnapproved,
    execCount, resQueued, originResultSeen, deliveredCount,
    pilotId, toolRan, toolBy, guestApproveDenied, guestSteerDenied,
    ownerApproved, raceSeen, strippedRefused
>>

(* The two envelopes are interchangeable: every action and invariant ranges over *)
(* both alike, and nothing here is a temporal property, so TLC checks one of    *)
(* each mirrored pair of states.                                               *)
SymEnvelopes == Permutations(Envelopes)

Phases == {"none", "running", "awaiting_perm", "done", "cancelled"}
ToolSeats == {"none", "owner"}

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
    /\ pilotId = [e \in Envelopes |-> None]
    /\ toolRan = [e \in Envelopes |-> FALSE]
    /\ toolBy = [e \in Envelopes |-> "none"]
    /\ guestApproveDenied = [e \in Envelopes |-> FALSE]
    /\ guestSteerDenied = [e \in Envelopes |-> FALSE]
    /\ ownerApproved = [e \in Envelopes |-> FALSE]
    /\ raceSeen = [e \in Envelopes |-> FALSE]
    /\ strippedRefused = [e \in Envelopes |-> FALSE]

InSeq(seq, val) == \E i \in DOMAIN seq : seq[i] = val

RemoveVal(seq, val) ==
    SelectSeq(seq, LAMBDA x : x # val)

(* A pilot uid of None is not queued and not executed. *)
RefuseStripped(e) ==
    /\ pilotId[e] = None
    /\ ~strippedRefused[e]
    /\ ~InSeq(envQueued, e)
    /\ ~targetReceived[e]
    /\ execCount[e] = 0
    /\ strippedRefused' = [strippedRefused EXCEPT ![e] = TRUE]
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, targetPhase, pendingPerm,
                   cancelRequested, executedUnapproved, execCount, resQueued,
                   originResultSeen, deliveredCount, pilotId, toolRan, toolBy,
                   guestApproveDenied, guestSteerDenied, ownerApproved, raceSeen>>

(* Owner enqueues an inline envelope. p is a real uid; None is RefuseStripped. *)
SendEnvelope(e, r, p) ==
    /\ ~InSeq(envQueued, e)
    /\ ~targetReceived[e]
    /\ execCount[e] = 0
    /\ pilotId[e] = None
    /\ Len(envQueued) < MaxQueue
    /\ p \in PilotIds
    /\ p # None
    /\ r \in ModeRanks
    /\ askedRank' = [askedRank EXCEPT ![e] = r]
    /\ effectiveRank' = [effectiveRank EXCEPT ![e] = Min(localCeiling, r)]
    /\ pilotId' = [pilotId EXCEPT ![e] = p]
    /\ envQueued' = Append(envQueued, e)
    /\ envInFlight' = [envInFlight EXCEPT ![e] = TRUE]
    /\ UNCHANGED <<ownerOnline, localCeiling, targetReceived, targetPhase,
                   pendingPerm, cancelRequested, executedUnapproved, execCount,
                   resQueued, originResultSeen, deliveredCount, toolRan, toolBy,
                   guestApproveDenied, guestSteerDenied, ownerApproved, raceSeen,
                   strippedRefused>>

(* Network flaps; durable queues remain intact. *)
ToggleLink ==
    /\ ownerOnline' = ~ownerOnline
    /\ UNCHANGED <<localCeiling, askedRank, effectiveRank, envQueued, envInFlight,
                   targetReceived, targetPhase, pendingPerm, cancelRequested,
                   executedUnapproved, execCount, resQueued, originResultSeen,
                   deliveredCount, pilotId, toolRan, toolBy, guestApproveDenied,
                   guestSteerDenied, ownerApproved, raceSeen, strippedRefused>>

(* Stale or missing side-channel metadata. stale is not stored and is not      *)
(* assigned: every value, including None, leaves the inlined Min in place.      *)
ApplyMetadataRace(e, stale) ==
    /\ pilotId[e] # None
    /\ ~raceSeen[e]
    /\ stale \in (ModeRanks \cup {None})
    /\ raceSeen' = [raceSeen EXCEPT ![e] = TRUE]
    /\ effectiveRank' = [effectiveRank EXCEPT ![e] = Min(localCeiling, askedRank[e])]
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, envQueued, envInFlight,
                   targetReceived, targetPhase, pendingPerm, cancelRequested,
                   executedUnapproved, execCount, resQueued, originResultSeen,
                   deliveredCount, pilotId, toolRan, toolBy, guestApproveDenied,
                   guestSteerDenied, ownerApproved, strippedRefused>>

(* Duplicate delivery dedupes on the envelope. A None uid is not executed. *)
DeliverEnvelope(e) ==
    /\ ownerOnline
    /\ InSeq(envQueued, e)
    /\ pilotId[e] # None
    /\ IF ~targetReceived[e]
          THEN /\ targetReceived' = [targetReceived EXCEPT ![e] = TRUE]
               /\ targetPhase' = [targetPhase EXCEPT ![e] = "running"]
               /\ execCount' = [execCount EXCEPT ![e] = @ + 1]
               /\ deliveredCount' = [deliveredCount EXCEPT ![e] = @ + 1]
          ELSE UNCHANGED <<targetReceived, targetPhase, execCount, deliveredCount>>
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, pendingPerm, cancelRequested, executedUnapproved,
                   resQueued, originResultSeen, pilotId, toolRan, toolBy,
                   guestApproveDenied, guestSteerDenied, ownerApproved, raceSeen,
                   strippedRefused>>

(* Sender drops the envelope only once the target has it. *)
AckEnvelope(e) ==
    /\ ownerOnline
    /\ InSeq(envQueued, e)
    /\ targetReceived[e]
    /\ pilotId[e] # None
    /\ envQueued' = RemoveVal(envQueued, e)
    /\ envInFlight' = [envInFlight EXCEPT ![e] = FALSE]
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank,
                   targetReceived, targetPhase, pendingPerm, cancelRequested,
                   executedUnapproved, execCount, resQueued, originResultSeen,
                   deliveredCount, pilotId, toolRan, toolBy, guestApproveDenied,
                   guestSteerDenied, ownerApproved, raceSeen, strippedRefused>>

(* Target asks for an elicited permission. Works while the owner is offline. *)
RequestPermission(e) ==
    /\ pilotId[e] # None
    /\ targetPhase[e] = "running"
    /\ ~pendingPerm[e]
    /\ ~cancelRequested[e]
    /\ pendingPerm' = [pendingPerm EXCEPT ![e] = TRUE]
    /\ targetPhase' = [targetPhase EXCEPT ![e] = "awaiting_perm"]
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, cancelRequested, executedUnapproved,
                   execCount, resQueued, originResultSeen, deliveredCount, pilotId,
                   toolRan, toolBy, guestApproveDenied, guestSteerDenied,
                   ownerApproved, raceSeen, strippedRefused>>

(* Owner cancel / steer clears a pending permission and does not run a tool. *)
RequestCancel(e) ==
    /\ pilotId[e] # None
    /\ targetPhase[e] \in {"running", "awaiting_perm"}
    /\ ~cancelRequested[e]
    /\ cancelRequested' = [cancelRequested EXCEPT ![e] = TRUE]
    /\ pendingPerm' = [pendingPerm EXCEPT ![e] = FALSE]
    /\ targetPhase' = [targetPhase EXCEPT ![e] = "cancelled"]
    /\ resQueued' = IF InSeq(resQueued, e) THEN resQueued ELSE Append(resQueued, e)
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, executedUnapproved, execCount,
                   originResultSeen, deliveredCount, pilotId, toolRan, toolBy,
                   guestApproveDenied, guestSteerDenied, ownerApproved, raceSeen,
                   strippedRefused>>

(* Owner approval resumes awaiting_perm. A late approval after cancel does not. *)
ApprovePermission(e) ==
    /\ pilotId[e] # None
    /\ targetPhase[e] \in {"awaiting_perm", "cancelled", "done"}
    /\ IF targetPhase[e] = "awaiting_perm" /\ pendingPerm[e] /\ ~cancelRequested[e]
          THEN /\ pendingPerm' = [pendingPerm EXCEPT ![e] = FALSE]
               /\ targetPhase' = [targetPhase EXCEPT ![e] = "running"]
               /\ ownerApproved' = [ownerApproved EXCEPT ![e] = TRUE]
          ELSE UNCHANGED <<pendingPerm, targetPhase, ownerApproved>>
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, cancelRequested, executedUnapproved,
                   execCount, resQueued, originResultSeen, deliveredCount, pilotId,
                   toolRan, toolBy, guestApproveDenied, guestSteerDenied, raceSeen,
                   strippedRefused>>

(* Guest approve of a pending permission: record the denial, change nothing else. *)
GuestApprove(e) ==
    /\ pilotId[e] # None
    /\ targetPhase[e] = "awaiting_perm"
    /\ pendingPerm[e]
    /\ ~cancelRequested[e]
    /\ ~guestApproveDenied[e]
    /\ guestApproveDenied' = [guestApproveDenied EXCEPT ![e] = TRUE]
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, targetPhase, pendingPerm,
                   cancelRequested, executedUnapproved, execCount, resQueued,
                   originResultSeen, deliveredCount, pilotId, toolRan, toolBy,
                   guestSteerDenied, ownerApproved, raceSeen, strippedRefused>>

(* Guest steer of a pending permission: same fail-closed refusal, not a cancel. *)
GuestSteer(e) ==
    /\ pilotId[e] # None
    /\ targetPhase[e] = "awaiting_perm"
    /\ pendingPerm[e]
    /\ ~cancelRequested[e]
    /\ ~guestSteerDenied[e]
    /\ guestSteerDenied' = [guestSteerDenied EXCEPT ![e] = TRUE]
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, targetPhase, pendingPerm,
                   cancelRequested, executedUnapproved, execCount, resQueued,
                   originResultSeen, deliveredCount, pilotId, toolRan, toolBy,
                   guestApproveDenied, ownerApproved, raceSeen, strippedRefused>>

(* The only tool write. Ask (effective 0) requires a prior owner approval. *)
RunTool(e) ==
    /\ pilotId[e] # None
    /\ targetPhase[e] = "running"
    /\ ~pendingPerm[e]
    /\ ~cancelRequested[e]
    /\ ~toolRan[e]
    /\ toolBy[e] = "none"
    /\ (effectiveRank[e] >= 1 \/ ownerApproved[e])
    /\ toolRan' = [toolRan EXCEPT ![e] = TRUE]
    /\ toolBy' = [toolBy EXCEPT ![e] = "owner"]
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, targetPhase, pendingPerm,
                   cancelRequested, executedUnapproved, execCount, resQueued,
                   originResultSeen, deliveredCount, pilotId, guestApproveDenied,
                   guestSteerDenied, ownerApproved, raceSeen, strippedRefused>>

(* Target finishes while the owner may be offline, and queues the result. *)
FinishOnTarget(e) ==
    /\ pilotId[e] # None
    /\ targetPhase[e] = "running"
    /\ ~pendingPerm[e]
    /\ ~cancelRequested[e]
    /\ targetPhase' = [targetPhase EXCEPT ![e] = "done"]
    /\ resQueued' = IF InSeq(resQueued, e) THEN resQueued ELSE Append(resQueued, e)
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, pendingPerm, cancelRequested,
                   executedUnapproved, execCount, originResultSeen, deliveredCount,
                   pilotId, toolRan, toolBy, guestApproveDenied, guestSteerDenied,
                   ownerApproved, raceSeen, strippedRefused>>

(* Origin collects the result when online. *)
DeliverAndAckResult(e) ==
    /\ ownerOnline
    /\ InSeq(resQueued, e)
    /\ pilotId[e] # None
    /\ originResultSeen' = [originResultSeen EXCEPT ![e] = TRUE]
    /\ resQueued' = RemoveVal(resQueued, e)
    /\ UNCHANGED <<ownerOnline, localCeiling, askedRank, effectiveRank, envQueued,
                   envInFlight, targetReceived, targetPhase, pendingPerm,
                   cancelRequested, executedUnapproved, execCount, deliveredCount,
                   pilotId, toolRan, toolBy, guestApproveDenied, guestSteerDenied,
                   ownerApproved, raceSeen, strippedRefused>>

Next ==
    \/ ToggleLink
    \/ \E e \in Envelopes : RefuseStripped(e)
    \/ \E e \in Envelopes, r \in ModeRanks, p \in PilotIds : SendEnvelope(e, r, p)
    \/ \E e \in Envelopes, stale \in (ModeRanks \cup {None}) : ApplyMetadataRace(e, stale)
    \/ \E e \in Envelopes :
          \/ DeliverEnvelope(e)
          \/ AckEnvelope(e)
          \/ RequestPermission(e)
          \/ RequestCancel(e)
          \/ ApprovePermission(e)
          \/ GuestApprove(e)
          \/ GuestSteer(e)
          \/ RunTool(e)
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
    /\ pilotId \in [Envelopes -> (PilotIds \cup {None})]
    /\ toolRan \in [Envelopes -> BOOLEAN]
    /\ toolBy \in [Envelopes -> ToolSeats]
    /\ guestApproveDenied \in [Envelopes -> BOOLEAN]
    /\ guestSteerDenied \in [Envelopes -> BOOLEAN]
    /\ ownerApproved \in [Envelopes -> BOOLEAN]
    /\ raceSeen \in [Envelopes -> BOOLEAN]
    /\ strippedRefused \in [Envelopes -> BOOLEAN]
    /\ Len(envQueued) <= MaxQueue
    /\ Len(resQueued) <= Cardinality(Envelopes)

(* Unacknowledged outbound envelopes and completed results stay queued. *)
DurableQueuePreserved ==
    /\ \A e \in Envelopes : envInFlight[e] => InSeq(envQueued, e)
    /\ \A e \in Envelopes :
          (targetPhase[e] \in {"done", "cancelled"} /\ ~originResultSeen[e])
          => InSeq(resQueued, e)

(* Effective mode is never looser than the target ceiling or the inlined ask. *)
LocalApprovalCeilingRespected ==
    \A e \in Envelopes :
        targetReceived[e] =>
            (effectiveRank[e] <= localCeiling /\ effectiveRank[e] <= askedRank[e])

(* askedRank against localCeiling is Min, including before delivery. *)
EffectiveIsMin ==
    \A e \in Envelopes : effectiveRank[e] = Min(localCeiling, askedRank[e])

(* A seen side channel did not replace the inlined Min and did not attach to None. *)
NoSilentPermissionChange ==
    \A e \in Envelopes :
        raceSeen[e] =>
            (/\ pilotId[e] # None
             /\ effectiveRank[e] = Min(localCeiling, askedRank[e])
             /\ effectiveRank[e] <= askedRank[e]
             /\ effectiveRank[e] <= localCeiling)

(* Delivery, a tool, or any phase past none implies a real pilot uid. *)
EnvelopeIdentity ==
    \A e \in Envelopes :
        (envInFlight[e] \/ targetReceived[e] \/ execCount[e] > 0 \/ toolRan[e]
            \/ targetPhase[e] # "none" \/ originResultSeen[e])
        => pilotId[e] # None

(* A refused None send, while still refused, has not been queued or executed. *)
StrippedEnvelopeNotExecuted ==
    \A e \in Envelopes :
        (strippedRefused[e] /\ pilotId[e] = None) =>
            (/\ execCount[e] = 0
             /\ deliveredCount[e] = 0
             /\ ~envInFlight[e]
             /\ ~targetReceived[e]
             /\ targetPhase[e] = "none"
             /\ ~toolRan[e]
             /\ ~originResultSeen[e]
             /\ ~InSeq(envQueued, e)
             /\ ~InSeq(resQueued, e))

(* The permission bit and the awaiting phase stay the same fact. *)
AwaitingMeansPending ==
    \A e \in Envelopes : (targetPhase[e] = "awaiting_perm") = pendingPerm[e]

(* Owner cancel clears a pending permission and does not mark an unapproved run. *)
CancelWinsOverPendingPermission ==
    \A e \in Envelopes :
        cancelRequested[e] =>
            (pendingPerm[e] = FALSE /\ targetPhase[e] = "cancelled" /\ ~executedUnapproved[e])

(* Guest approve/steer does not resume, cancel, or authorize an Ask tool. *)
GuestFailClosed ==
    \A e \in Envelopes :
        /\ ((guestApproveDenied[e] \/ guestSteerDenied[e]) /\
                ~ownerApproved[e] /\ ~cancelRequested[e])
            => (targetPhase[e] = "awaiting_perm" /\ pendingPerm[e])
        /\ ((guestApproveDenied[e] \/ guestSteerDenied[e]) =>
                (/\ pilotId[e] # None
                 /\ ~executedUnapproved[e]
                 /\ effectiveRank[e] = Min(localCeiling, askedRank[e])
                 /\ (toolRan[e] => toolBy[e] = "owner")))

(* A tool ran as the owner, with a real uid, and Ask required an owner approve. *)
ToolsNeedOwnerAuth ==
    \A e \in Envelopes :
        /\ toolRan[e] = (toolBy[e] = "owner")
        /\ (toolRan[e] =>
                (/\ pilotId[e] # None
                 /\ ~executedUnapproved[e]
                 /\ effectiveRank[e] = Min(localCeiling, askedRank[e])
                 /\ (effectiveRank[e] >= 1 \/ ownerApproved[e])))

(* No action sets an unapproved execution. A write that did would fail this. *)
NeverExecutedUnapproved ==
    \A e \in Envelopes : executedUnapproved[e] = FALSE

(* Retries never run the envelope twice. *)
OriginNeverDoubleRuns ==
    \A e \in Envelopes : execCount[e] <= 1 /\ deliveredCount[e] <= 1

(* A finished target already ran once under the ceiling, owner link or not. *)
PilotRunsEvenIfOwnerOffline ==
    \A e \in Envelopes :
        targetPhase[e] \in {"done", "cancelled"} =>
            (execCount[e] = 1 /\ effectiveRank[e] <= localCeiling /\ pilotId[e] # None)
=============================================================================
