------------------------------ MODULE RoomSync -------------------------------
(* Multi-machine room sync for Nova v2 (crates/core/src/ids.rs, store.rs,     *)
(* memlayers/oplog.rs, and crates/seq-peer).                                  *)
(* Models:                                                                    *)
(*   - Room/thread creation on any machine with immutable UUIDv7 room_uid.    *)
(*   - Explicit membership (no auto-created phantom copies on other peers).   *)
(*   - Durable FIFO outbound queue across connect/disconnect cycles.          *)
(*   - Idempotent retry/ack delivery (at-most-once application per seq).      *)
(*   - Two-phase host transfer preserving room_uid, seq, and lifecycle state. *)
(*   - Settling (remains visible in Settled view) vs archiving (kept in store *)
(*     with archived flag, hidden from main list).                            *)
EXTENDS Naturals, Sequences, FiniteSets, TLC

CONSTANTS Machines, Rooms, Uids, MaxSeq, MaxOps, None

ASSUME Cardinality(Machines) >= 2 /\ Cardinality(Uids) >= Cardinality(Rooms)
       /\ MaxSeq >= 3 /\ MaxOps >= MaxSeq

SymMachines == Permutations(Machines)

Statuses == {"none", "active", "settled", "archived"}
OpKinds == {"create", "event", "settle", "archive", "reopen", "move"}

OpRecord == [
    room : Rooms,
    uid : Uids,
    seq : 1..MaxSeq,
    kind : OpKinds,
    status : {"active", "settled", "archived"}
]

VARIABLES
    connected,
    opCount,
    created,
    roomUid,
    initialUid,
    host,
    transferring,
    members,
    status,
    roomSeq,
    roomLog,
    outbox,
    queuedSeq,
    localRooms,
    localUid,
    localStatus,
    localVisible,
    localSeq,
    deliverCount

vars == <<
    connected, opCount, created, roomUid, initialUid, host, transferring,
    members, status, roomSeq, roomLog, outbox, queuedSeq, localRooms,
    localUid, localStatus, localVisible, localSeq, deliverCount
>>

Larger(a, b) == IF a >= b THEN a ELSE b

\* Range of sequence s[from..Len(s)] (1-indexed).
SliceFrom(s, from) ==
    IF from > Len(s) THEN <<>>
    ELSE [i \in 1..(Len(s) - from + 1) |-> s[from + i - 1]]

Init ==
    /\ connected \in BOOLEAN
    /\ opCount = 0
    /\ created = {}
    /\ roomUid = [r \in Rooms |-> None]
    /\ initialUid = [r \in Rooms |-> None]
    /\ host = [r \in Rooms |-> None]
    /\ transferring = [r \in Rooms |-> None]
    /\ members = [r \in Rooms |-> {}]
    /\ status = [r \in Rooms |-> "none"]
    /\ roomSeq = [r \in Rooms |-> 0]
    /\ roomLog = [r \in Rooms |-> <<>>]
    /\ outbox = [m1 \in Machines |-> [m2 \in Machines |-> <<>>]]
    /\ queuedSeq = [m1 \in Machines |-> [m2 \in Machines |-> [r \in Rooms |-> 0]]]
    /\ localRooms = [m \in Machines |-> {}]
    /\ localUid = [m \in Machines |-> [r \in Rooms |-> None]]
    /\ localStatus = [m \in Machines |-> [r \in Rooms |-> "none"]]
    /\ localVisible = [m \in Machines |-> [r \in Rooms |-> FALSE]]
    /\ localSeq = [m \in Machines |-> [r \in Rooms |-> 0]]
    /\ deliverCount = [m \in Machines |-> [r \in Rooms |-> [s \in 1..MaxSeq |-> 0]]]

\* Conceptually models UUIDv7 minting: disjoint globally unique ID per created room.
FreshUid == CHOOSE u \in Uids : \A x \in created : roomUid[x] # u

\* Create a local thread/room on machine m. Initially private to {m} (no phantom threads).
CreateRoom(m, r) ==
    /\ opCount < MaxOps
    /\ r \notin created
    /\ LET u == FreshUid
           op == [room |-> r, uid |-> u, seq |-> 1, kind |-> "create", status |-> "active"]
       IN /\ opCount' = opCount + 1
          /\ created' = created \cup {r}
          /\ roomUid' = [roomUid EXCEPT ![r] = u]
          /\ initialUid' = [initialUid EXCEPT ![r] = u]
          /\ host' = [host EXCEPT ![r] = m]
          /\ members' = [members EXCEPT ![r] = {m}]
          /\ status' = [status EXCEPT ![r] = "active"]
          /\ roomSeq' = [roomSeq EXCEPT ![r] = 1]
          /\ roomLog' = [roomLog EXCEPT ![r] = <<op>>]
          /\ localRooms' = [localRooms EXCEPT ![m] = @ \cup {r}]
          /\ localUid' = [localUid EXCEPT ![m][r] = u]
          /\ localStatus' = [localStatus EXCEPT ![m][r] = "active"]
          /\ localVisible' = [localVisible EXCEPT ![m][r] = TRUE]
          /\ localSeq' = [localSeq EXCEPT ![m][r] = 1]
          /\ deliverCount' = [deliverCount EXCEPT ![m][r][1] = @ + 1]
    /\ UNCHANGED <<connected, transferring, outbox, queuedSeq>>

\* Helper: enqueue op for every peer member of room r (excluding sender m).
EnqueueToMembers(m, r, op, memSet) ==
    [p \in Machines |->
        IF p \in memSet \ {m}
        THEN outbox[m][p] \o <<op>>
        ELSE outbox[m][p]]

UpdateQueuedForMembers(m, r, s, memSet) ==
    [p \in Machines |->
        IF p \in memSet \ {m}
        THEN [queuedSeq[m][p] EXCEPT ![r] = Larger(@, s)]
        ELSE queuedSeq[m][p]]

\* Authoritative host m emits a room mutation (event, settle, archive, or reopen).
MutateRoom(m, r, kind, nextStatus) ==
    /\ opCount < MaxOps
    /\ r \in created
    /\ host[r] = m
    /\ transferring[r] = None
    /\ roomSeq[r] < MaxSeq
    /\ CASE kind = "event"   -> status[r] = "active" /\ nextStatus = "active"
         [] kind = "settle"  -> status[r] = "active" /\ nextStatus = "settled"
         [] kind = "archive" -> status[r] \in {"active", "settled"} /\ nextStatus = "archived"
         [] kind = "reopen"  -> status[r] \in {"settled", "archived"} /\ nextStatus = "active"
         [] OTHER -> FALSE
    /\ LET s == roomSeq[r] + 1
           op == [room |-> r, uid |-> roomUid[r], seq |-> s, kind |-> kind, status |-> nextStatus]
       IN /\ opCount' = opCount + 1
          /\ status' = [status EXCEPT ![r] = nextStatus]
          /\ roomSeq' = [roomSeq EXCEPT ![r] = s]
          /\ roomLog' = [roomLog EXCEPT ![r] = Append(@, op)]
          /\ localStatus' = [localStatus EXCEPT ![m][r] = nextStatus]
          /\ localVisible' = [localVisible EXCEPT ![m][r] = (nextStatus # "archived")]
          /\ localSeq' = [localSeq EXCEPT ![m][r] = s]
          /\ deliverCount' = [deliverCount EXCEPT ![m][r][s] = @ + 1]
          /\ outbox' = [outbox EXCEPT ![m] = EnqueueToMembers(m, r, op, members[r])]
          /\ queuedSeq' = [queuedSeq EXCEPT ![m] = UpdateQueuedForMembers(m, r, s, members[r])]
    /\ UNCHANGED <<connected, created, roomUid, initialUid, host, transferring, members, localRooms, localUid>>

\* Explicitly invite peer p to room r, queuing missing oplog history in FIFO order.
InviteMember(m, r, p) ==
    /\ r \in created
    /\ host[r] = m
    /\ transferring[r] = None
    /\ p \in Machines \ members[r]
    /\ LET start == queuedSeq[m][p][r] + 1
           backfill == SliceFrom(roomLog[r], start)
       IN /\ members' = [members EXCEPT ![r] = @ \cup {p}]
          /\ outbox' = [outbox EXCEPT ![m][p] = @ \o backfill]
          /\ queuedSeq' = [queuedSeq EXCEPT ![m][p][r] = roomSeq[r]]
    /\ UNCHANGED <<connected, opCount, created, roomUid, initialUid, host, transferring, status,
                   roomSeq, roomLog, localRooms, localUid, localStatus, localVisible, localSeq, deliverCount>>

\* Phase 1 of host transfer: host m retires writes and queues the move op to peer to.
BeginHostTransfer(m, r, to) ==
    /\ opCount < MaxOps
    /\ r \in created
    /\ host[r] = m
    /\ to \in Machines \ {m}
    /\ transferring[r] = None
    /\ roomSeq[r] < MaxSeq
    /\ LET s == roomSeq[r] + 1
           op == [room |-> r, uid |-> roomUid[r], seq |-> s, kind |-> "move", status |-> status[r]]
           newLog == Append(roomLog[r], op)
           newMem == members[r] \cup {to}
           start == queuedSeq[m][to][r] + 1
           toQueue == SliceFrom(newLog, start)
       IN /\ opCount' = opCount + 1
          /\ transferring' = [transferring EXCEPT ![r] = to]
          /\ members' = [members EXCEPT ![r] = newMem]
          /\ roomSeq' = [roomSeq EXCEPT ![r] = s]
          /\ roomLog' = [roomLog EXCEPT ![r] = newLog]
          /\ localSeq' = [localSeq EXCEPT ![m][r] = s]
          /\ deliverCount' = [deliverCount EXCEPT ![m][r][s] = @ + 1]
          /\ outbox' = [outbox EXCEPT ![m] =
                [p \in Machines |->
                    IF p = to THEN outbox[m][p] \o toQueue
                    ELSE IF p \in newMem \ {m} THEN outbox[m][p] \o <<op>>
                    ELSE outbox[m][p]]]
          /\ queuedSeq' = [queuedSeq EXCEPT ![m] = UpdateQueuedForMembers(m, r, s, newMem)]
    /\ UNCHANGED <<connected, created, roomUid, initialUid, host, status,
                   localRooms, localUid, localStatus, localVisible>>

\* Phase 2 of host transfer: target `to` finishes takeover once caught up through the move op.
CompleteHostTransfer(to, r) ==
    /\ r \in created
    /\ transferring[r] = to
    /\ r \in localRooms[to]
    /\ localSeq[to][r] = roomSeq[r]
    /\ LET oldHost == host[r]
       IN /\ host' = [host EXCEPT ![r] = to]
          /\ transferring' = [transferring EXCEPT ![r] = None]
          \* Old host already applied 1..roomSeq[r]; new host only queues ops > roomSeq[r] to oldHost.
          /\ queuedSeq' = [queuedSeq EXCEPT ![to][oldHost][r] = Larger(@, roomSeq[r])]
    /\ UNCHANGED <<connected, opCount, created, roomUid, initialUid, members, status, roomSeq, roomLog,
                   outbox, localRooms, localUid, localStatus, localVisible, localSeq, deliverCount>>

\* Network disconnects or reconnects; durable outbox is preserved intact.
ToggleLink ==
    /\ connected' = ~connected
    /\ UNCHANGED <<opCount, created, roomUid, initialUid, host, transferring, members, status, roomSeq,
                   roomLog, outbox, queuedSeq, localRooms, localUid, localStatus, localVisible,
                   localSeq, deliverCount>>

\* Receiver `to` processes the head of `from`'s durable outbox (idempotent if already applied).
DeliverHead(from, to) ==
    /\ connected
    /\ from # to
    /\ outbox[from][to] # <<>>
    /\ LET op == Head(outbox[from][to])
           r == op.room
       IN IF r \in created /\ to \in members[r] /\ op.seq = localSeq[to][r] + 1
             THEN /\ localRooms' = [localRooms EXCEPT ![to] = @ \cup {r}]
                  /\ localUid' = [localUid EXCEPT ![to][r] = op.uid]
                  /\ localStatus' = [localStatus EXCEPT ![to][r] = op.status]
                  /\ localVisible' = [localVisible EXCEPT ![to][r] = (op.status # "archived")]
                  /\ localSeq' = [localSeq EXCEPT ![to][r] = op.seq]
                  /\ deliverCount' = [deliverCount EXCEPT ![to][r][op.seq] = @ + 1]
             ELSE UNCHANGED <<localRooms, localUid, localStatus, localVisible, localSeq, deliverCount>>
    /\ UNCHANGED <<connected, opCount, created, roomUid, initialUid, host, transferring, members, status,
                   roomSeq, roomLog, outbox, queuedSeq>>

\* Sender `from` pops the head of `outbox[from][to]` only after `to` has applied (or skipped) it.
AckHead(from, to) ==
    /\ connected
    /\ from # to
    /\ outbox[from][to] # <<>>
    /\ LET op == Head(outbox[from][to])
           r == op.room
       IN /\ (r \in created /\ to \in members[r]) => op.seq <= localSeq[to][r]
          /\ outbox' = [outbox EXCEPT ![from][to] = Tail(@)]
    /\ UNCHANGED <<connected, opCount, created, roomUid, initialUid, host, transferring, members, status,
                   roomSeq, roomLog, queuedSeq, localRooms, localUid, localStatus, localVisible,
                   localSeq, deliverCount>>

Next ==
    \/ ToggleLink
    \/ \E m \in Machines, r \in Rooms : CreateRoom(m, r)
    \/ \E m \in Machines, r \in Rooms :
          \/ MutateRoom(m, r, "event", "active")
          \/ MutateRoom(m, r, "settle", "settled")
          \/ MutateRoom(m, r, "archive", "archived")
          \/ MutateRoom(m, r, "reopen", "active")
    \/ \E m, p \in Machines, r \in Rooms : InviteMember(m, r, p) \/ BeginHostTransfer(m, r, p)
    \/ \E m \in Machines, r \in Rooms : CompleteHostTransfer(m, r)
    \/ \E m1, m2 \in Machines : DeliverHead(m1, m2) \/ AckHead(m1, m2)

Spec == Init /\ [][Next]_vars

-------------------------------------------------------------------------------
(* Invariants *)

TypeOK ==
    /\ connected \in BOOLEAN
    /\ opCount \in 0..MaxOps
    /\ created \subseteq Rooms
    /\ roomUid \in [Rooms -> Uids \cup {None}]
    /\ initialUid \in [Rooms -> Uids \cup {None}]
    /\ host \in [Rooms -> Machines \cup {None}]
    /\ transferring \in [Rooms -> Machines \cup {None}]
    /\ members \in [Rooms -> SUBSET Machines]
    /\ status \in [Rooms -> Statuses]
    /\ roomSeq \in [Rooms -> 0..MaxSeq]
    /\ localRooms \in [Machines -> SUBSET Rooms]
    /\ localUid \in [Machines -> [Rooms -> Uids \cup {None}]]
    /\ localStatus \in [Machines -> [Rooms -> Statuses]]
    /\ localVisible \in [Machines -> [Rooms -> BOOLEAN]]
    /\ localSeq \in [Machines -> [Rooms -> 0..MaxSeq]]
    /\ \A m1, m2 \in Machines : \A i \in DOMAIN outbox[m1][m2] : outbox[m1][m2][i] \in OpRecord
    /\ \A m \in Machines, r \in Rooms, s \in 1..MaxSeq : deliverCount[m][r][s] \in 0..2

UniqueRoomUid ==
    /\ \A r \in created : roomUid[r] \in Uids /\ roomUid[r] = initialUid[r]
    /\ \A r1, r2 \in created : r1 # r2 => roomUid[r1] # roomUid[r2]
    /\ \A m \in Machines : \A r \in localRooms[m] : localUid[m][r] = roomUid[r]
    /\ \A m \in Machines : \A r1, r2 \in localRooms[m] : r1 # r2 => localUid[m][r1] # localUid[m][r2]

HostTransferPreservesRoom ==
    \A r \in created :
        /\ host[r] \in Machines
        /\ host[r] \in members[r]
        /\ r \in localRooms[host[r]]
        /\ localUid[host[r]][r] = initialUid[r]
        /\ localSeq[host[r]][r] = roomSeq[r]
        /\ localStatus[host[r]][r] = status[r]

NoPhantomThread ==
    \A m \in Machines : \A r \in localRooms[m] :
        /\ r \in created
        /\ m \in members[r]

SettledStaysVisible ==
    /\ \A r \in created : status[r] = "settled" => localVisible[host[r]][r]
    /\ \A m \in Machines : \A r \in localRooms[m] :
          localStatus[m][r] = "settled" => localVisible[m][r]

DeliveredAtMostOnce ==
    \A m \in Machines, r \in Rooms, s \in 1..MaxSeq :
        deliverCount[m][r][s] <= 1

FIFORoomDelivery ==
    /\ \A m1, m2 \in Machines, r \in Rooms :
          \A i, j \in DOMAIN outbox[m1][m2] :
              (i < j /\ outbox[m1][m2][i].room = r /\ outbox[m1][m2][j].room = r)
              => outbox[m1][m2][i].seq < outbox[m1][m2][j].seq
    /\ \A m \in Machines : \A r \in localRooms[m] :
          \A s \in 1..localSeq[m][r] : deliverCount[m][r][s] = 1
=============================================================================
