---------------------------- MODULE DeviceConnect ----------------------------
(* Nova Connect: one account's computers in the registry (crates/seq-id,     *)
(* crates/seq-idd) and the Connect layer that serves them over sealed peers  *)
(* (crates/seq-shell/src/account.rs, peers/connect.rs, crates/seq-bridge/    *)
(* src/connect.rs).                                                          *)
(*                                                                           *)
(* Owner computers are driven by the person; Attacker computers hold a       *)
(* session the person was phished out of (GitHub device-code phishing) after *)
(* the account's first computer joined, and a machine key of their own.      *)
(* PhishBeforeJoin widens that to any time after the first registration.     *)
(*                                                                           *)
(* SignIn: the device flow ends with a verified primary email; enroll()      *)
(*   refuses a revoked key, resumes an active one (bind at the next status)  *)
(*   and registers any other with a fresh register nonce, as Pending. A      *)
(*   pending computer may sign in again, which renews its registration.      *)
(* Lapse: FIRST_CLAIM_MS passes with no new registration from a pending      *)
(*   computer (it was wiped, or simply left waiting).                        *)
(* Bootstrap: Registry::admit_machine's first-computer rule: an unbound      *)
(*   session, the target signs for itself, it is the earliest registration  *)
(*   that has not lapsed, nothing is active yet.                             *)
(* Admit: a pending machine goes active on a proof signed by the machine the *)
(*   session is bound to, which must be active (admission_digest commits to  *)
(*   the key and circle), once the person typed the 96-bit code the new      *)
(*   computer shows (account::check_code). The approver links it into its    *)
(*   device circle.                                                          *)
(* Refresh: account::status through refresh(): binds an active machine's     *)
(*   session, takes the circle, and sets Connect's active list; a registry   *)
(*   error or an unbound session clears it (fail closed) and Connect drops   *)
(*   the streams of keys no longer listed (State::retain).                   *)
(* Revoke: needs a session bound to another active machine and that          *)
(*   machine's fresh signature over the removal; the target's bound          *)
(*   sessions die; the revoker removes it from Connect and its circle at     *)
(*   once. Other computers learn it at their next refresh or circle sync.    *)
(* Open: a Connect stream (connect.open/io, connect.take): the requester's   *)
(*   own check (ask -> check) and the server's check (answer -> check): the  *)
(*   key is in the server's active list and its circle. The target is        *)
(*   127.0.0.1 (LoopbackGuard::validate_port) on a port the server announced *)
(*   as a preview (LoopbackGuard::with_allowed_ports).                       *)
(*                                                                           *)
(* Fix flags (TRUE is the code): CheckNonce (take_nonce consumes once),      *)
(* CheckFirst (the bootstrap target is first), PassLapsed (a lapsed          *)
(* registration is not first), CheckNoneActive (and nothing is active),     *)
(* CheckSigner (the signer is the session's active machine), HumanCheckSound *)
(* (the approver admits only the computer whose code it typed, and an       *)
(* attacker cannot make its key show that code: 96 bits typed from the new  *)
(* computer's screen, never echoed from the row), KillSessions (revoke       *)
(* deletes the target's sessions), CheckRevokeProof (revoke needs the bound  *)
(* machine's fresh signature), ClearOnFailure (refresh() clears Connect on   *)
(* error), CheckEachCall (every Connect call checks both admissions; retain *)
(* drops what is no longer listed), LoopbackGuard, AllowedPorts. Each is a   *)
(* control: FALSE plants the bug and TLC finds it (README.md).               *)
(* CanLoseKey: a pending computer can be wiped for good.                     *)
EXTENDS Naturals, FiniteSets

CONSTANTS Owner, Attacker, None,
          CheckNonce, CheckFirst, PassLapsed, CheckNoneActive, CheckSigner,
          HumanCheckSound, KillSessions, CheckRevokeProof, ClearOnFailure,
          CheckEachCall, LoopbackGuard, AllowedPorts,
          CanLoseKey, PhishBeforeJoin

Machines == Owner \cup Attacker
ASSUME Owner \cap Attacker = {} /\ None \notin Machines
ASSUME \A f \in {CheckNonce, CheckFirst, PassLapsed, CheckNoneActive, CheckSigner,
                 HumanCheckSound, KillSessions, CheckRevokeProof, ClearOnFailure,
                 CheckEachCall, LoopbackGuard, AllowedPorts, CanLoseKey, PhishBeforeJoin} :
         f \in BOOLEAN

RegStates == {"none", "pending", "active", "revoked"}
\* Where a stream lands: a loopback port the server announced as a preview,
\* another loopback port, or an address off the computer.
Dests == {"preview", "port", "lan"}

VARIABLES
    reg,         \* registry machine state
    pos,         \* registration order (machines ORDER BY rowid): 0 before it registers
    lapsed,      \* pending registrations not renewed within FIRST_CLAIM_MS
    sess,        \* each computer's own session: none, unbound, bound (to itself)
    xTo,         \* an attacker session bound to an owner machine (replayed bind)
    view,        \* each owner computer's Connect active list
    circle,      \* each owner computer's copy of the signed device circle
    truth,       \* the latest signed circle
    tunnels,     \* live Connect streams <<requester, server, destination>>
    regUp,       \* the registry answers
    failed,      \* owner computers whose last refresh failed
    lost,        \* owner computers wiped while pending
    admittedBy,  \* who admitted each machine (itself for the first computer)
    revokedBy    \* who revoked each machine

vars == <<reg, pos, lapsed, sess, xTo, view, circle, truth, tunnels, regUp, failed, lost,
          admittedBy, revokedBy>>

Active == {m \in Machines : reg[m] = "active"}
Usable(o) == o \in Owner \ lost
Registered == {m \in Machines : pos[m] > 0}
\* The machine the bootstrap rule names: the earliest registration, passing
\* over a lapsed one.
Claimants == {m \in Registered : PassLapsed => m \notin lapsed}
First == IF Claimants = {} THEN None
         ELSE CHOOSE m \in Claimants : \A n \in Claimants : pos[m] <= pos[n]
\* The account's first computer joined.
Rooted == \E m \in Machines : admittedBy[m] = m

TypeOK ==
    /\ reg \in [Machines -> RegStates]
    /\ pos \in [Machines -> 0..Cardinality(Machines)]
    /\ lapsed \subseteq Machines
    /\ sess \in [Machines -> {"none", "unbound", "bound"}]
    /\ xTo \in Owner \cup {None}
    /\ view \in [Owner -> SUBSET Machines]
    /\ circle \in [Owner -> SUBSET Machines]
    /\ truth \subseteq Machines
    /\ tunnels \subseteq (Machines \X Owner \X Dests)
    /\ regUp \in BOOLEAN
    /\ failed \subseteq Owner
    /\ lost \subseteq Owner
    /\ admittedBy \in [Machines -> Machines \cup {None}]
    /\ revokedBy \in [Machines -> Machines \cup {None}]

Init ==
    /\ reg = [m \in Machines |-> "none"]
    /\ pos = [m \in Machines |-> 0]
    /\ lapsed = {}
    /\ sess = [m \in Machines |-> "none"]
    /\ xTo = None
    /\ view = [o \in Owner |-> {}]
    /\ circle = [o \in Owner |-> {}]
    /\ truth = {}
    /\ tunnels = {}
    /\ regUp = TRUE
    /\ failed = {}
    /\ lost = {}
    /\ admittedBy = [m \in Machines |-> None]
    /\ revokedBy = [m \in Machines |-> None]

\* Connect drops every stream whose either end no longer admits the other.
Admits(t, v, c) ==
    {s \in t : /\ s[1] \in v[s[2]] /\ s[1] \in c[s[2]]
               /\ (s[1] \in Owner => s[2] \in v[s[1]] /\ s[2] \in c[s[1]])}
Kept(t, v, c) == IF CheckEachCall THEN Admits(t, v, c) ELSE t

\* The device flow, then enroll(). A phished session exists only once the
\* account's first computer joined (PhishBeforeJoin: once it registered).
SignIn(m) ==
    /\ regUp
    /\ sess[m] # "bound"
    /\ m \notin lost
    /\ m \in Attacker => IF PhishBeforeJoin THEN Registered \cap Owner # {} ELSE Rooted
    /\ reg[m] # "revoked"
    /\ sess' = [sess EXCEPT ![m] = "unbound"]
    /\ reg' = [reg EXCEPT ![m] = IF reg[m] = "active" THEN "active" ELSE "pending"]
    /\ pos' = IF pos[m] = 0 THEN [pos EXCEPT ![m] = Cardinality(Registered) + 1] ELSE pos
    /\ lapsed' = lapsed \ {m}
    /\ UNCHANGED <<xTo, view, circle, truth, tunnels, regUp, failed, lost, admittedBy, revokedBy>>

\* FIRST_CLAIM_MS passes with no new registration from a pending computer.
Lapse(m) ==
    /\ reg[m] = "pending"
    /\ m \notin lapsed
    /\ lapsed' = lapsed \cup {m}
    /\ UNCHANGED <<reg, pos, sess, xTo, view, circle, truth, tunnels, regUp, failed, lost,
                   admittedBy, revokedBy>>

\* Registry::admit_machine, the first-computer rule.
Bootstrap(m) ==
    /\ regUp
    /\ m \notin lost
    /\ sess[m] = "unbound"
    /\ reg[m] = "pending"
    /\ CheckFirst => m = First
    /\ CheckNoneActive => \A n \in Machines : reg[n] \in {"none", "pending"}
    /\ reg' = [reg EXCEPT ![m] = "active"]
    /\ admittedBy' = [admittedBy EXCEPT ![m] = m]
    /\ UNCHANGED <<pos, lapsed, sess, xTo, view, circle, truth, tunnels, regUp, failed, lost,
                   revokedBy>>

\* Whoever sits at the approver admits the pending row: an attacker admits
\* anything; the person admits an owner computer, and without a sound check
\* also a look-alike row while one of their own computers waits.
Approves(i, t) ==
    \/ i \in Attacker
    \/ t \in Owner
    \/ /\ ~HumanCheckSound
       /\ \E o \in Owner \ lost : o # t /\ reg[o] = "pending"

Admit(i, t) ==
    /\ regUp
    /\ i # t
    /\ i \in Attacker \/ Usable(i)
    /\ IF CheckSigner THEN sess[i] = "bound" /\ reg[i] = "active" ELSE sess[i] # "none"
    /\ reg[t] = "pending"
    /\ Approves(i, t)
    /\ reg' = [reg EXCEPT ![t] = "active"]
    /\ admittedBy' = [admittedBy EXCEPT ![t] = i]
    /\ truth' = truth \cup {i, t}
    /\ circle' = IF i \in Owner THEN [circle EXCEPT ![i] = @ \cup {i, t}] ELSE circle
    /\ view' = IF i \in Owner THEN [view EXCEPT ![i] = {m \in Machines : reg'[m] = "active"}]
               ELSE view
    /\ failed' = failed \ {i}
    /\ UNCHANGED <<pos, lapsed, sess, xTo, tunnels, regUp, lost, revokedBy>>

\* account::status through refresh(): the 30 s monitor, connect.status and every
\* Connect call. An error or a session that is not bound clears the active list.
Refresh(o) ==
    /\ Usable(o)
    /\ IF ~regUp
       THEN /\ view' = IF ClearOnFailure THEN [view EXCEPT ![o] = {}] ELSE view
            /\ failed' = failed \cup {o}
            /\ UNCHANGED <<sess, circle>>
       ELSE LET bound == sess[o] # "none" /\ reg[o] = "active"
            IN /\ sess' = [sess EXCEPT ![o] = IF bound THEN "bound" ELSE @]
               /\ view' = [view EXCEPT ![o] =
                            IF bound THEN {m \in Machines : reg[m] = "active"} ELSE {}]
               /\ circle' = IF bound /\ o \in truth THEN [circle EXCEPT ![o] = truth]
                            ELSE circle
               /\ failed' = failed \ {o}
    /\ tunnels' = Kept(tunnels, view', circle')
    /\ UNCHANGED <<reg, pos, lapsed, xTo, truth, regUp, lost, admittedBy, revokedBy>>

\* The signed circle reaches a member (sync), additions and removals alike.
CircleSync(o) ==
    /\ Usable(o)
    /\ o \in truth
    /\ circle[o] # truth
    /\ circle' = [circle EXCEPT ![o] = truth]
    /\ tunnels' = Kept(tunnels, view, circle')
    /\ UNCHANGED <<reg, pos, lapsed, sess, xTo, view, truth, regUp, failed, lost, admittedBy,
                   revokedBy>>

DoRevoke(i, t) ==
    /\ regUp
    /\ i # t
    /\ reg[t] = "active"
    /\ reg' = [reg EXCEPT ![t] = "revoked"]
    /\ sess' = [sess EXCEPT ![t] = IF @ = "bound" /\ KillSessions THEN "none" ELSE @]
    /\ xTo' = IF xTo = t THEN None ELSE xTo
    /\ revokedBy' = [revokedBy EXCEPT ![t] = i]

\* account::revoke from a computer the session is bound to, signed by it.
Revoke(i, t) ==
    /\ i \in Attacker \/ Usable(i)
    /\ sess[i] = "bound"
    /\ reg[i] = "active"
    /\ DoRevoke(i, t)
    /\ truth' = truth \ {t}
    /\ circle' = IF i \in Owner THEN [circle EXCEPT ![i] = @ \ {t}] ELSE circle
    /\ view' = IF i \in Owner THEN [view EXCEPT ![i] = {m \in Machines : reg'[m] = "active"}]
               ELSE view
    /\ tunnels' = Kept(tunnels, view', circle')
    /\ failed' = failed \ {i}
    /\ UNCHANGED <<pos, lapsed, regUp, lost, admittedBy>>

\* A bind attestation is not tied to the session that sends it. Without the
\* single-use nonce a spent one would bind the attacker's session too.
ReplayBind(m) ==
    /\ ~CheckNonce
    /\ regUp
    /\ \E a \in Attacker : sess[a] # "none"
    /\ m \in Owner
    /\ sess[m] = "bound"
    /\ xTo = None
    /\ xTo' = m
    /\ UNCHANGED <<reg, pos, lapsed, sess, view, circle, truth, tunnels, regUp, failed, lost,
                   admittedBy, revokedBy>>

\* The attacker's session, bound to an owner machine, removes another one. A
\* removal needs that machine's own fresh signature, which the attacker lacks.
AttackerRevoke(t) ==
    /\ ~CheckRevokeProof
    /\ xTo # None
    /\ reg[xTo] = "active"
    /\ \E a \in Attacker : sess[a] # "none" /\ DoRevoke(a, t)
    /\ t # xTo
    /\ UNCHANGED <<pos, lapsed, view, circle, truth, tunnels, regUp, failed, lost, admittedBy>>

\* Sign out everywhere: any session of the person ends every session.
SignOut(m) ==
    /\ regUp
    /\ sess[m] # "none"
    /\ sess' = [n \in Machines |-> "none"]
    /\ xTo' = None
    /\ UNCHANGED <<reg, pos, lapsed, view, circle, truth, tunnels, regUp, failed, lost,
                   admittedBy, revokedBy>>

\* A Connect stream from k to o. An attacker's client skips its own checks and
\* asks for any destination; the server's guard decides where it lands.
Open(k, o, d) ==
    /\ Usable(o)
    /\ k # o
    /\ k \in Owner => /\ Usable(k) /\ regUp /\ reg[o] = "active"
                      /\ o \in view[k] /\ o \in circle[k]
    /\ k \in view[o] /\ k \in circle[o]
    /\ AllowedPorts => d = "preview"
    /\ tunnels' = tunnels \cup {<<k, o, IF LoopbackGuard /\ d = "lan" THEN "port" ELSE d>>}
    /\ UNCHANGED <<reg, pos, lapsed, sess, xTo, view, circle, truth, regUp, failed, lost,
                   admittedBy, revokedBy>>

Close(s) ==
    /\ s \in tunnels
    /\ tunnels' = tunnels \ {s}
    /\ UNCHANGED <<reg, pos, lapsed, sess, xTo, view, circle, truth, regUp, failed, lost,
                   admittedBy, revokedBy>>

Outage ==
    /\ regUp' = ~regUp
    /\ UNCHANGED <<reg, pos, lapsed, sess, xTo, view, circle, truth, tunnels, failed, lost,
                   admittedBy, revokedBy>>

Lose(o) ==
    /\ CanLoseKey
    /\ Usable(o)
    /\ reg[o] = "pending"
    /\ lost' = lost \cup {o}
    /\ tunnels' = {s \in tunnels : s[1] # o /\ s[2] # o}
    /\ UNCHANGED <<reg, pos, lapsed, sess, xTo, view, circle, truth, regUp, failed,
                   admittedBy, revokedBy>>

Next ==
    \/ \E m \in Machines : SignIn(m) \/ Lapse(m) \/ Bootstrap(m) \/ SignOut(m) \/ AttackerRevoke(m)
    \/ \E i, t \in Machines : Admit(i, t) \/ Revoke(i, t)
    \/ \E o \in Owner : Refresh(o) \/ CircleSync(o) \/ Lose(o) \/ ReplayBind(o)
    \/ \E k \in Machines, o \in Owner, d \in Dests : Open(k, o, d)
    \/ \E s \in tunnels : Close(s)
    \/ Outage

Spec == Init /\ [][Next]_vars

\* Time passes, so a wiped computer's registration lapses; the registry comes
\* back after an outage; the person keeps signing in on a computer that waits,
\* and it takes the first place whenever the registry offers it.
Fairness ==
    /\ WF_vars(~regUp /\ Outage)
    /\ \A o \in Owner : WF_vars(o \in lost /\ Lapse(o))
    /\ \A o \in Owner : SF_vars(reg[o] = "pending" /\ SignIn(o))
    /\ \A o \in Owner : SF_vars(Bootstrap(o))

LiveSpec == Spec /\ Fairness

-----------------------------------------------------------------------------
(* Invariants of the mechanism.                                              *)

\* Only one computer ever admits itself, the first, and only while nothing is active.
AtMostOneRoot == Cardinality({m \in Machines : admittedBy[m] = m}) <= 1

\* Every admission traces back through admitted machines to that one root.
AdmittedByAdmitted ==
    \A m \in Machines : admittedBy[m] \notin {None, m} => admittedBy[admittedBy[m]] # None

\* A session can be bound only to an active machine; revocation kills it.
BoundMeansActive == \A m \in Machines : sess[m] = "bound" => reg[m] = "active"

\* Every live stream is admitted on the server's side, by its active list and circle,
\* and an owner requester admits its server the same way.
TunnelsAuthorized == tunnels = Admits(tunnels, view, circle)

\* The revoker stops serving and asking the revoked key in the same step.
RevokerStopsAtOnce ==
    \A t \in Machines :
        revokedBy[t] \in Owner =>
            /\ t \notin view[revokedBy[t]]
            /\ \A s \in tunnels : ~(s[1] = t /\ s[2] = revokedBy[t])
            /\ \A s \in tunnels : ~(s[1] = revokedBy[t] /\ s[2] = t)

\* A refresh that could not reach the registry leaves Connect closed.
FailedRefreshClears ==
    \A o \in failed : view[o] = {} /\ \A s \in tunnels : s[2] # o /\ s[1] # o

\* A stream reaches only the server's own loopback.
LoopbackOnly == \A s \in tunnels : s[3] # "lan"

\* And only a port the server announced as a preview.
PreviewsOnly == \A s \in tunnels : s[3] = "preview"

-----------------------------------------------------------------------------
(* A phished session never gets in.                                          *)

AttackerNeverAdmitted == \A a \in Attacker : reg[a] \in {"none", "pending"}
NoForeignStream == \A s \in tunnels : s[1] \in Owner
\* No owner computer is ever revoked through an attacker's session.
OnlyOwnersRevoke == \A t \in Owner : revokedBy[t] \in Owner \cup {None}

-----------------------------------------------------------------------------
(* A lost first computer never locks the account (liveness, LiveSpec).       *)

\* An owner computer waiting while nothing is active is not stuck for good:
\* some computer becomes active, unless this one is wiped too.
NoDeadAccount ==
    \A o \in Owner :
        (Active = {} /\ reg[o] = "pending" /\ o \notin lost) ~> (Active # {} \/ o \in lost)

-----------------------------------------------------------------------------
(* Known gap, by design (README.md).                                         *)

\* Revocation is everywhere at once (it is not: a third computer serves the
\* revoked key until its next refresh or circle sync).
RevokeIsGlobalAtOnce == \A s \in tunnels : reg[s[1]] # "revoked"
=============================================================================
