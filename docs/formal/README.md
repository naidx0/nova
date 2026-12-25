# Formal checks

The TLA+ specs here (`Approvals`, `BridgeSession`, `BridgeSessionHung`, `DeviceConnect`, `ProviderFallback`, `RemotePilot`,
`RoomSync`, `SlotLifecycle`) and the Lean proofs
in `lean/` (`Approval.lean`, `RemotePilot.lean`) run nightly through `scripts/formal-check.mjs`. The machines below are
checked another way: each has a pure core in its crate and an ordinary test that walks every sequence of its events up
to a bound, breadth first, and prints the shortest sequence that breaks a sentence. Each sentence has a control: one
transition broken on purpose, which the walk must catch. A change to the machine adds its event and its sentence to the
walk first.

## Approvals (`Approvals` and `lean/Approval.lean`)

`docs/formal/Approvals.tla` (`Approvals.cfg`, 122,064 distinct states) is one run of `ApprovalHub::request_why` and the ceiling
on its mode.
Ranks match `Mode::rank`: Ask 0, Edits 1, Auto 2, Skip 3, and `effective_mode` keeps the lower one. `request_why` does
not read the mode. A run with no policy is denied. Computer use is denied unless the seat is attended or this person's
own paired computer. A call a read-only run refuses is denied. A vendor question (`AskUserQuestion`,
`request_user_input`, `elicitation`) or `ExitPlanMode` is a card, and an unattended or declining run is denied it
instead. Anything else the person's own run allows, with no card, including a generated `rm` in Skip. A peer run is a
card except `mcp__seq__team` and a harness owner-ask. Detach denies a pending card in the same step the run closes, so
a late answer is not a separate state here. A Pilot's must-ask connector call (`ApprovalHub::pilot_ask`, the call
`pilotSend`) is a card below full autonomy (on its own, or Skip), denied when nobody is at the run or it reads only,
and judged as any call under full autonomy. `Approval.lean` proves that function and the ceiling. `RemotePilot.lean`
still has the three-step rank; that correction belongs with the remote-pilot spec.

## The desktop session (`BridgeSession`)

`docs/formal/BridgeSession.tla` (`BridgeSession.cfg`, 550,504 distinct states, depth 23) is one launch of the desktop
app: Electron's main process (`desktop/main.cjs`) and the engine it spawns, `seq-bridge`
(`crates/seq-bridge/src/main.rs`). Electron hands a fresh credential over stdin, the bridge binds loopback and accepts
one WebSocket that carries the bearer and no Origin, then drops its listener. Faults at any step: the socket drops, the
bridge or Electron crashes, the window closes or its renderer dies. Invariants: only Electron connects (`OnlyElectron`),
nothing connects after it (`ListenerOneShot`), a card is allowed only by an answer over the live socket and every other
end is a deny (`AllowNeedsAnswer`), a dead engine leaves no card, agent run or shell behind (`DeadLeavesNothing`),
events reach the window in the order emitted, none twice (`InOrder`, `PerTurnMonotonic`), a call's reply goes out after
every event its turn emitted before it (`ReplyAfterItsEvents`), and a quit never ends Electron while the bridge runs
(`QuitWaitsForBridge`). Properties: losing the socket or Electron always ends the engine (`LossEndsBridge`,
`NoOrphanBridge`), and a quit always ends (`QuitEnds`). Each has a control (a planted bug that TLC catches), and
`crates/seq-guards/tests/bridge_session.rs` pins every code fact the model assumes; change one and the model changes in
the same commit.

Two constants carry the Wave 2 fixes, and both checked configs set them TRUE; the guard fails if either config
says FALSE or the code loses the fact. `HeldQuit`: `before-quit` calls
`preventDefault` while the bridge runs and quits again when it exits, and `lost()` with no window calls `app.exit` only
on that exit; the 3 s kill bounds both waits. FALSE ends Electron without waiting. `Biased`: the bridge's `tokio::select!` is `biased;` with the events arm above the reply arm. An event is
a synchronous `try_send` on an unbounded channel, so every event a call emits is queued before its reply. With FALSE
(no fixed order) TLC finds Emit, Reply, SelReply: the reply leaves first. This orders only the events emitted before
the reply. A turn's `text` and `done`, which come after `message` returns, still follow its reply.

`BridgeSessionHung` (`BridgeSessionHung.cfg`, 6,391 distinct states, depth 18) is the same spec with
`HangPossible = TRUE`: teardown may block forever. Its properties are `QuitLeavesNoOrphan` and `QuitEnds`. With
`HeldQuit = FALSE` TLC gives the earlier orphan: Quit, Notice, ElectronExit, Hang. Electron quits, its kill timer dies
with it, and the bridge outlives the app holding the instance lock. With the held quit, a quit waits and the timer
ends the bridge; `lost()` with no window waits the same way before `app.exit`. One end of Electron waits for nothing:
a crash, also during a held quit (Quit, ElectronCrash, Notice, Hang), still orphans a bridge whose teardown hangs.
Closing it needs the bridge to end itself a bounded time after its stdin closes, whatever its teardown is doing.
`NoOrphanBridge` stays in the hang-free config only.

The terminal's descendants are real processes, so a test covers them, not the model:
`crates/seq-guards/tests/conpty_orphans.rs` (Windows) runs `cmd.exe /d` under a real pseudoconsole with a foreground
child, a `start /b` child and a `DETACHED_PROCESS` grandchild, then tears down in `Session::drop`'s order. Both
attached children end: the pseudoconsole's input closing sends them CTRL_CLOSE. The detached one survives. Under a
kill-on-close job object none survive. Left out: the agent CLI's own `mcp-approve` socket (`Approvals` models the hub).

## Nova Connect (`DeviceConnect`)

`docs/formal/DeviceConnect.tla` is one account's computers in the registry (`crates/seq-id`, `crates/seq-idd`) and
the Connect layer that serves them (`crates/seq-shell/src/account.rs`, `peers/connect.rs`,
`crates/seq-bridge/src/connect.rs`). Two owner computers and one attacker computer that holds a session the person
was phished out of (GitHub device-code phishing) after the first computer joined. Actions: sign in and register
(again, for a pending computer, which renews its registration), a pending registration lapsing
(`seq_id::FIRST_CLAIM_MS`), the first-computer bootstrap, admit, refresh (bind, take the circle, set Connect's active
list, clear it on a registry error), circle sync, revoke, sign out everywhere, a registry outage, a pending computer
wiped for good, and a Connect stream (preview or handoff) opened and closed.

`DeviceConnect.cfg` is the shipped code: 31,608 distinct states, depth 22. Every invariant holds:

- `AtMostOneRoot`: one computer ever admits itself.
- `AdmittedByAdmitted`: every admission traces back to it.
- `BoundMeansActive`: a bound session sits on an active machine.
- `TunnelsAuthorized`: every live stream is admitted by the server's active list and circle, and by an owner
  requester's.
- `RevokerStopsAtOnce`: the revoker stops serving and asking the revoked key in the same step.
- `FailedRefreshClears`: a failed refresh leaves Connect closed.
- `LoopbackOnly`: a stream reaches only the server's loopback.
- `PreviewsOnly`: and only a port the server announced as a preview (an `App:` URL of one of its threads,
  `LoopbackGuard::with_allowed_ports`).
- `AttackerNeverAdmitted`, `NoForeignStream`, `OnlyOwnersRevoke`: the phished session never yields an active key,
  a stream or a revocation. The approver types the 96-bit code the new computer shows (`account::check_code`, on
  every admit entry point); the pending row never carries it, so no click can echo it (`HumanCheckSound`). A
  removal needs the bound machine's fresh signature (`CheckRevokeProof`).

Under `LiveSpec` (the registry comes back after an outage, a wiped computer's registration lapses, and the person
keeps signing in on a computer that waits) the property `NoDeadAccount` holds: an owner computer waiting while
nothing is active is not stuck for good. A first computer wiped before it admitted itself stops holding the first
place once its registration lapses, and the next computer to sign in becomes first (`PassLapsed`).

Controls, each run by hand from the shipped config with the named flags flipped and one property checked:

| Flags set FALSE (or TRUE where named) | Breaks | Steps |
|---|---|---|
| `HumanCheckSound` | `AttackerNeverAdmitted`; `NoForeignStream` | 7; 7 |
| `PassLapsed` | `NoDeadAccount` (a lasso: the wiped first computer keeps the place) | 8 |
| `CheckRevokeProof` and `CheckNonce` | `OnlyOwnersRevoke` (a replayed bind, then a removal) | 9 |
| `AllowedPorts` | `PreviewsOnly` | 7 |
| `AllowedPorts` and `LoopbackGuard` | `LoopbackOnly` | 7 |
| `CheckSigner` | `AdmittedByAdmitted` | 3 |
| `KillSessions` | `BoundMeansActive` | 8 |
| `ClearOnFailure` | `FailedRefreshClears` | 5 |
| `CheckEachCall` | `TunnelsAuthorized` | 8 |
| `CheckFirst` and `CheckNoneActive` | `AtMostOneRoot` | 4 |
| `CheckFirst`, with `PhishBeforeJoin` TRUE | `AttackerNeverAdmitted` | 3 |

Defence in depth, each alone breaks nothing: `CheckRevokeProof` (without a replayed bind the attacker has no bound
session), `CheckNonce` (a replayed bind cannot sign a removal), `LoopbackGuard` (an announced port is a loopback
one), `CheckNoneActive` (the first registration already implies it). Non-vacuity: a stream, a revocation, a second
admission, a failed refresh, a phished session, a wiped first computer and a root that did not register first are
each reachable (each "never" probe fails in 2 to 7 steps).

What the fix for a wiped first computer costs, and the other known gap, both kept out of the config:

- `PhishBeforeJoin` TRUE: a phished session that arrives between the first computer's registration and its
  self-admission takes the first place if that registration lapses: SignIn(a), Lapse(a), SignIn(x), Bootstrap(x),
  4 steps. The old rule (first registration forever, `PassLapsed` FALSE) excludes it (43,584 states) at the price of
  `NoDeadAccount`. An account with no active computer has nothing to protect yet; the window is the ten minutes a
  registered first computer may wait without admitting itself, which `enroll` does in the same sign-in.
- `RevokeIsGlobalAtOnce` with three owner computers: a third computer serves a revoked key until its next refresh
  (every 30 s) or circle sync, 11 steps.

Left out: the sealed transport's handshakes, the handoff's parts (`peers::env::tests` covers them), the port
forward's byte pump and its backoff (`peers::env::tests::an_idle_preview_stream_backs_off_and_wakes_on_data`), the
registry's per-client limit on provider sign-ins (`crates/seq-idd/tests/http.rs`), and more than one attacker.

## The staged update

`crates/seq-shell/src/update.rs`: `Core` (what this run verified and unpacked) and `step(&Core, Event)`, and
`accepted` (what a start takes from the marker). The walk is `update::model::every_order_of_update_events_to_the_depth_keeps_the_four_sentences`
in `crates/seq-shell/src/update/model.rs`, to depth 13 (about 34,000 states, under a second); its controls are
`each_sentence_breaks_in_the_walk_when_one_transition_does`. Events: a check begins (two at once, answering in either
order), a check answers, a download is asked, unpacks and ends, Later on any folder, a restart, a hand install of a
build that lists another key, the staged folder removed by hand. Sentences: (1) a start puts in place only what, when
staged, the newest check to answer in that run verified, with a key the starting build lists, and no refusal answered
since; (2) only a version above the starting build's; (3) only a whole unpacked app, else the install is unchanged (the app a start puts in place is the one it unpacks
from the staged archive, after the manifest beside it verifies with the starting build's own keys and gives the
archive's size and sha256: `a_start_that_cannot_verify_the_stage_drops_it_and_keeps_the_app`);
(4) the marker names a whole folder of its version, and a folder it stops naming goes with it. It checks every order
of the decisions, with the disk as a hand model (one event per effect); it is not a proof about the filesystem.
A restart is one atomic event that overlaps no other process. Left out: a crash inside an effect, a delete that
fails, a second process (`updates/.lock` runs each stage, withdrawal and start whole across processes:
`the_update_lock_is_held_across_a_stage_a_withdrawal_and_a_start`), a second download in flight (each download unpacks into a tree of its own, under a number
never handed out again), and the swap (`a_swap_stopped_at_any_step_leaves_an_app_that_starts` stops the process
before each of its disk steps in turn and starts again). The effects' own orders have tests in `update.rs`: a withdrawal under the lock, a
marker replaced in one rename before the old tree goes, and what a withdrawal may remove. A change to `fetch`,
`stage`, `unmark` or `apply_with` changes the model in the same commit.

## A computer leaves

`crates/seq-shell/src/peers/leave.rs`: `Leave` (the computers removed here, those that removed this one, and how this
one stands with linking again) and `step(&Leave, Event)`. The walk is
`peers::leave::model::every_order_of_leaving_events_to_the_depth_keeps_the_five_sentences` in
`crates/seq-shell/src/peers/leave/model.rs`, to depth 14 (about 4,200 states, closed by depth 12, under a second); its
controls are `each_sentence_breaks_in_the_walk_when_one_transition_does`. Two computers, A and X. Events: A removes X,
A's unlink and circle reach X, X reads the account's list that says so, either turns on or off or restarts, A holds
something for X, X sends A something of the link, X drops mail while A is off, A reads its mailbox, the person links
them again or asks to at X, X links a server over SSH. Sentences: (1) after the removal nothing X sends is acted on;
(2) once both are on and the unlink has gone, X says A ended the link; (3) nothing A held for X remains once the link
ended, and no mail of X's stays in A's mailbox after A reads it; (4) X says it was removed exactly while it is out and
not linked; (5) hearing its removal never ends a server link. The links, the circle, the wire and what each side holds
are a hand model of `unlink`, `end_link`, `on_ended_there` (devices.rs), `circle_changed`, `drop_circle` (social.rs)
and `mail_in` (mailbox.rs); the circle's own fold has its every-order test in `seq-peer`. Left out: a third computer,
read replies and answered approvals (keyed by request, not by computer), the store failing mid-write.

## A watch across computers

`crates/seq-shell/src/peers/env/watched.rs`: `Watched` (the watch held, whether its view is trusted, when it is asked
again, its probe, its refusals in a row, whether what it watched is gone) and `step(&Watched, Event)`, which
`Viewing` in `peers/env.rs` calls for each shell and each open thread. The walk is
`peers::env::watched::model::every_order_of_a_watchs_events_to_the_depth_keeps_the_five_sentences` in
`crates/seq-shell/src/peers/env/watched/model.rs`, once for a shell and once for a thread, to depth 24 (312 and 375
states, the same at depth 32, under a second); its controls are
`each_sentence_breaks_in_the_walk_when_one_transition_does`. Events: the link goes, or comes (a new session may come
without the old one going), the other computer answers, refuses or times out, pushes, answers what was said again
(a sign of life, or the end of a watch it no longer serves), restarts, this computer's network starts again, time
passes to the next timer, a shell has something open here or not, a thread's window closes, the thread is discarded
there. A pass (`Probe`, then `Tick`) follows each event. Sentences: (1) with the link up and quiet, a watch wanted is
live again; (2) a shell's status is trusted only while its watch is current, answered and not probing; (3) a thread
closed here or discarded there holds no watch and no timer; (4) a refused watch waits 15 s, twice as long each time in
a row, to 120 s, and a shell with nothing open is not asked again; (5) an item is read only against the counters of
the watch it came on. The endpoint, the other computer and the callers' effects are a hand model of `Viewing` and
`view_started` (env.rs) and of seq-peer's endpoint. A computer that restarts is heard as no link event here: sentence 1
then holds only because a watch heard nothing from in `KEEP_MS` asks whether it is still served (control `NoKeep`).
The walk reads a shell's answer to that ask as an item read (`Read`); the code reads its `{}` as `Heard`, and only while
the shell is trusted, which is the same, as only a trusted shell asks. An ask unanswered for `PING_MS` lets the watch go
only once its computer has answered one; the walk's other computer always answers.
Left out: several watches at once, and the computer watched's side (its feeds of an earlier network of its watcher go
within `IDLE_MS`, by the live test `a_watchers_old_network_feeds_go_with_no_link_event_and_nothing_moving`).

## Room identity and sync (`RoomSync`)

`docs/formal/RoomSync.tla` (`RoomSync.cfg`, 14,886 distinct states) models multi-machine room identity and durable sync
for Schema v55 `rooms` (`crates/core/src/{ids.rs, rooms.rs, memlayers/oplog.rs}`). It checks: (1) `UniqueRoomUid`:
each created thread has an immutable UUIDv7 `room_uid` that never collides across machines; (2) `NoPhantomThread`:
machines never materialize local copies without explicit room membership; (3) `HostTransferPreservesRoom`: two-phase
host transfer keeps the room identity, sequence order and lifecycle state intact; (4) `SettledStaysVisible`: settling a
room leaves it visible while archiving hides it from active lists; (5) `DeliveredAtMostOnce` and `FIFORoomDelivery`:
idempotent sequence deduplication across reconnect cycles.

## Portable Remote Pilot (`RemotePilot` and `lean/RemotePilot.lean`)

`docs/formal/RemotePilot.tla` (`RemotePilot.cfg`) and `docs/formal/lean/RemotePilot.lean` model an inline envelope,
durable queues, and the owner cancel-vs-permission race. Bounds: 2 envelopes, queue length 2, mode ranks
`{0,1,2}` (Ask, Auto, Skip), one abstract pilot uid `{p1}`. The two envelopes are
interchangeable (`SymEnvelopes`), so TLC 2.19 checks 11,904,938 distinct states in place of all 23,806,520.
The ranks-and-queues model, before identity and guest actions, was 13,326 states.

TLC checks: (1) `DurableQueuePreserved`, unacknowledged envelopes and completed results survive link flaps;
(2) `EffectiveIsMin` and `LocalApprovalCeilingRespected`, `effectiveRank = Min(localCeiling, askedRank)`;
(3) `NoSilentPermissionChange`, a stale or missing side-channel rank does not replace that min;
(4) `EnvelopeIdentity` and `StrippedEnvelopeNotExecuted`, delivery or a tool requires `pilotId # None`, and a refused
`None` send is not executed; (5) `CancelWinsOverPendingPermission` and `AwaitingMeansPending`, owner cancel clears a
pending permission and a late approval does not resume it; (6) `GuestFailClosed` and `ToolsNeedOwnerAuth`, a guest
approve or steer of a pending permission is recorded and does not resume, cancel, or run a tool; a tool runs only as
the owner, and at rank 0 only after the owner approved; (7) `OriginNeverDoubleRuns` and `PilotRunsEvenIfOwnerOffline`.

The spec does not refine the Rust runner. It has no signature, name, instructions, model, memory, or work folder.
Lean adds the same ceiling facts plus definitional checks that execution tracks a present pilot uid, a guest seat
cannot run tools, and a stale rank does not change the min. No `sorry`.
