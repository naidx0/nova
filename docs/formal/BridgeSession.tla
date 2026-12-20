---------------------------- MODULE BridgeSession ----------------------------
(* One ephemeral launch only. Persistent mode has a separate lifetime.      *)
(* One launch of the desktop app: Electron's main process (desktop/main.cjs) *)
(* and the engine it spawns, seq-bridge (crates/seq-bridge/src/main.rs).     *)
(*                                                                            *)
(* Electron writes a fresh 64-hex credential on the bridge's stdin; the       *)
(* bridge binds 127.0.0.1:0 and prints the port. Connect(who) is             *)
(* accept_hdr_async with `allowed`: the bearer must match and no Origin may  *)
(* be sent. The first accepted socket drops the listener (drop(listener)),   *)
(* so nothing can connect afterwards; the 15 s connect timeout ends a bridge *)
(* nobody reached. The intruder is any web content (a preview pane, a page   *)
(* in a browser): it cannot read the credential and its WebSocket always     *)
(* carries an Origin.                                                         *)
(* The sandboxed Teach recorder uses trace IPC scoped to its preview frame.    *)
(* It exposes no page API and has no access to the bridge credential or RPC.   *)
(*                                                                            *)
(* The bridge's loop breaks on stdin EOF (parent.next_line), a close frame,  *)
(* or a dead socket (Notice). Teardown is run() returning: Terminals::drop   *)
(* kills every PTY shell (Session::drop), the agent run's job object closes  *)
(* (process_wrap JobObject, kill on close) and a pending card dies with the  *)
(* run, which is a deny. A crash of the bridge gets the same cleanup from    *)
(* the OS: the job object and the pseudoconsole close with the process.      *)
(*                                                                            *)
(* Electron: stop() rejects every pending call, terminates the socket, ends  *)
(* the bridge's stdin and arms a 3 s kill (KillTimer). A window close, a     *)
(* renderer crash (render-process-gone -> app.quit) and before-quit all run  *)
(* stop() and then quit (ElectronExit); a lost engine runs stop() and shows  *)
(* "offline" while the window stays, and with no window it calls app.exit.  *)
(* A hard crash of Electron closes the pipe and the socket at once. The kill *)
(* timer lives in Electron's process: it cannot fire once Electron exited.   *)
(*                                                                            *)
(* HeldQuit: TRUE is the held quit: before-quit calls preventDefault while   *)
(* the bridge runs and quits again on its exit, and lost() with no window    *)
(* calls app.exit only on that exit; the 3 s kill bounds both waits. FALSE   *)
(* ends Electron without waiting (main.cjs before the fix).                  *)
(*                                                                            *)
(* Events (app.events, one async channel, one WebSocket, webContents.send)   *)
(* are FIFO end to end; an event that arrives before the window exists is    *)
(* dropped. Replies travel on a second channel (rx). Emit is a synchronous   *)
(* try_send on an unbounded channel, so every event a call emits is queued   *)
(* before its reply is. Biased: TRUE is `biased;` with the events arm above  *)
(* the reply arm, so a reply leaves only when no event waits (SelReply).     *)
(* FALSE is select! in no fixed order: a reply may overtake an event emitted *)
(* before it.                                                                 *)
(*                                                                            *)
(* HangPossible: TRUE lets teardown block (a Drop that never returns).       *)
(* BridgeSession.cfg keeps it FALSE; BridgeSessionHung.cfg sets it TRUE and  *)
(* checks that a quit still never leaves the bridge running.                 *)
EXTENDS Naturals, Sequences, FiniteSets

CONSTANTS Asks, Shells, Turns, MaxEmit, HangPossible, HeldQuit, Biased

Who == {"electron", "intruder"}
HasKey == [w \in Who |-> w = "electron"]
SendsOrigin == [w \in Who |-> w = "intruder"]
Auth(w) == HasKey[w] /\ ~SendsOrigin[w]

VARIABLES
    electron,  \* "up" | "gone"
    closing,   \* stop() has run (main.cjs `closing`)
    quitting,  \* app.quit is under way
    renderer,  \* "none" (no window yet) | "up" | "gone"
    stdin,     \* "open" | "eof": the bridge's parent pipe
    timer,     \* the 3 s kill is armed in Electron
    listener,  \* the bridge's TcpListener is open
    ws,        \* "none" | "open" | "closed"
    accepted,  \* every client the bridge accepted
    bridge,    \* "starting" | "listening" | "up" | "tearing" | "hung" | "dead"
    run,       \* the agent run: "none" | "live" | "killed"
    ask,       \* per card: "none" | "pending" | "allowed" | "denied"
    answered,  \* per card: answered, and whether the window's socket was live
    shell,     \* per terminal: "none" | "live" | "dead"
    log,       \* every event emitted, in order: <<turn, n>>
    queue,     \* emitted, not yet sent to the renderer
    seen,      \* what the renderer received, in order
    how,       \* how Electron is ending: "none" | "quit" | "exit" | "crash"
    held,      \* this quit waits for the bridge to end (before-quit preventDefault)
    rxq,       \* replies in rx, not yet sent: <<turn, events of that turn emitted before it>>
    replied,   \* turns whose call has replied
    sent,      \* per turn: events the bridge has sent on the socket
    early      \* a reply went out before an event its turn emitted ahead of it

ext == <<how, held, rxq, replied, sent, early>>
vars == <<electron, closing, quitting, renderer, stdin, timer, listener, ws,
          accepted, bridge, run, ask, answered, shell, log, queue, seen, ext>>

Alive == {"starting", "listening", "up", "tearing", "hung"}

TypeOK ==
    /\ electron \in {"up", "gone"}
    /\ closing \in BOOLEAN /\ quitting \in BOOLEAN /\ timer \in BOOLEAN
    /\ renderer \in {"none", "up", "gone"}
    /\ stdin \in {"open", "eof"}
    /\ listener \in BOOLEAN
    /\ ws \in {"none", "open", "closed"}
    /\ accepted \subseteq Who
    /\ bridge \in Alive \cup {"dead"}
    /\ run \in {"none", "live", "killed"}
    /\ ask \in [Asks -> {"none", "pending", "allowed", "denied"}]
    /\ answered \in [Asks -> {"no", "live", "dead"}]
    /\ shell \in [Shells -> {"none", "live", "dead"}]
    /\ how \in {"none", "quit", "exit", "crash"} /\ held \in BOOLEAN
    /\ replied \subseteq Turns
    /\ sent \in [Turns -> 0..MaxEmit] /\ early \in BOOLEAN

Init ==
    /\ electron = "up" /\ closing = FALSE /\ quitting = FALSE
    /\ renderer = "none" /\ stdin = "open" /\ timer = FALSE
    /\ listener = FALSE /\ ws = "none" /\ accepted = {}
    /\ bridge = "starting" /\ run = "none"
    /\ ask = [a \in Asks |-> "none"] /\ answered = [a \in Asks |-> "no"]
    /\ shell = [p \in Shells |-> "none"]
    /\ log = <<>> /\ queue = <<>> /\ seen = <<>>
    /\ how = "none" /\ held = FALSE /\ rxq = <<>> /\ replied = {}
    /\ sent = [t \in Turns |-> 0] /\ early = FALSE

\* Everything the process owned ends with it: shells, the run, its cards.
Reap ==
    /\ run' = IF run = "live" THEN "killed" ELSE run
    /\ ask' = [a \in Asks |-> IF ask[a] = "pending" THEN "denied" ELSE ask[a]]
    /\ shell' = [p \in Shells |-> IF shell[p] = "live" THEN "dead" ELSE shell[p]]

\* ---- the bridge -----------------------------------------------------------
Listen ==
    /\ bridge = "starting" /\ stdin = "open"
    /\ bridge' = "listening" /\ listener' = TRUE
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, ws,
                   accepted, run, ask, answered, shell, log, queue, seen, ext>>

Connect(w) ==
    /\ bridge = "listening" /\ listener /\ Auth(w)
    /\ w = "electron" => electron = "up" /\ ~closing
    /\ ws' = "open" /\ listener' = FALSE /\ bridge' = "up"
    /\ accepted' = accepted \cup {w}
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer,
                   run, ask, answered, shell, log, queue, seen, ext>>

\* run(): no credential line on stdin is "Missing launcher", exit 1.
NoLauncher ==
    /\ bridge = "starting" /\ stdin = "eof"
    /\ bridge' = "dead"
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, run, ask, answered, shell, log, queue, seen, ext>>

ConnectTimeout ==
    /\ bridge = "listening"
    /\ bridge' = "dead" /\ listener' = FALSE
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, ws,
                   accepted, run, ask, answered, shell, log, queue, seen, ext>>

Notice ==
    /\ bridge = "up" /\ (stdin = "eof" \/ ws = "closed")
    /\ bridge' = "tearing"
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, run, ask, answered, shell, log, queue, seen, ext>>

Teardown ==
    /\ bridge = "tearing"
    /\ bridge' = "dead" /\ Reap
    /\ ws' = IF ws = "open" THEN "closed" ELSE ws
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   accepted, answered, log, queue, seen, ext>>

Hang ==
    /\ HangPossible /\ bridge = "tearing"
    /\ bridge' = "hung"
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, run, ask, answered, shell, log, queue, seen, ext>>

BridgeCrash ==
    /\ bridge \in Alive
    /\ bridge' = "dead" /\ listener' = FALSE /\ Reap
    /\ ws' = IF ws = "open" THEN "closed" ELSE ws
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer,
                   accepted, answered, log, queue, seen, ext>>

\* ---- work inside a live session ----------------------------------------
StartRun ==
    /\ bridge = "up" /\ run = "none"
    /\ run' = "live"
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, bridge, ask, answered, shell, log, queue, seen, ext>>

Ask(a) ==
    /\ run = "live" /\ ask[a] = "none"
    /\ ask' = [ask EXCEPT ![a] = "pending"]
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, bridge, run, answered, shell, log, queue, seen, ext>>

\* The window's frame can reach rpc.rs "answer": request() refuses a closed socket.
Live == bridge = "up" /\ ws = "open" /\ electron = "up" /\ ~closing /\ renderer = "up"

Answer(a, d) ==
    /\ Live /\ ask[a] = "pending"
    /\ ask' = [ask EXCEPT ![a] = d]
    /\ answered' = [answered EXCEPT ![a] = IF Live THEN "live" ELSE "dead"]
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, bridge, run, shell, log, queue, seen, ext>>

OpenShell(p) ==
    /\ bridge = "up" /\ ws = "open" /\ shell[p] = "none"
    /\ shell' = [shell EXCEPT ![p] = "live"]
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, bridge, run, ask, answered, log, queue, seen, ext>>

CloseShell(p) ==
    /\ shell[p] = "live"
    /\ shell' = [shell EXCEPT ![p] = "dead"]
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, bridge, run, ask, answered, log, queue, seen, ext>>

Count(t, s) == Cardinality({i \in 1..Len(s) : s[i][1] = t})

Emit(t) ==
    /\ bridge = "up" /\ run = "live" /\ Len(log) < MaxEmit
    /\ log' = Append(log, <<t, Count(t, log) + 1>>)
    /\ queue' = Append(queue, <<t, Count(t, log) + 1>>)
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, bridge, run, ask, answered, shell, seen, ext>>

\* The select! events arm: the next event goes on the socket; main.cjs
\* forwards it only while the window exists, else drops it.
Deliver ==
    /\ bridge = "up" /\ ws = "open" /\ electron = "up" /\ queue # <<>>
    /\ seen' = IF renderer = "up" THEN Append(seen, Head(queue)) ELSE seen
    /\ sent' = [sent EXCEPT ![Head(queue)[1]] = @ + 1]
    /\ queue' = Tail(queue)
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, bridge, run, ask, answered, shell, log,
                   how, held, rxq, replied, early>>

\* A turn's call (message, post) returns: its reply enters rx after every
\* event it emitted, since emit is a synchronous try_send.
Reply(t) ==
    /\ bridge = "up" /\ t \notin replied
    /\ rxq' = Append(rxq, <<t, Count(t, log)>>)
    /\ replied' = replied \cup {t}
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, bridge, run, ask, answered, shell, log, queue,
                   seen, how, held, sent, early>>

\* The select! reply arm. Biased: it wins only when the events arm has nothing.
SelReply ==
    /\ bridge = "up" /\ ws = "open" /\ rxq # <<>>
    /\ Biased => queue = <<>>
    /\ early' = (early \/ sent[Head(rxq)[1]] < Head(rxq)[2])
    /\ rxq' = Tail(rxq)
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   ws, accepted, bridge, run, ask, answered, shell, log, queue,
                   seen, how, held, replied, sent>>

\* ---- Electron -------------------------------------------------------------
OpenWindow ==
    /\ electron = "up" /\ ~closing /\ renderer = "none" /\ ws = "open"
    /\ renderer' = "up"
    /\ UNCHANGED <<electron, closing, quitting, stdin, timer, listener, ws,
                   accepted, bridge, run, ask, answered, shell, log, queue, seen, ext>>

\* stop(): pending calls rejected, socket terminated, stdin ended, kill armed.
\* A second stop() returns at once (`if (closing) return`).
Stop ==
    /\ closing' = TRUE
    /\ ws' = IF ~closing /\ ws = "open" THEN "closed" ELSE ws
    /\ stdin' = "eof"
    /\ timer' = IF closing THEN timer ELSE bridge \in Alive

\* Window close, before-quit, render-process-gone: stop(), then app.quit.
\* Also after a loss, when the person closes the "offline" window.
Quit ==
    /\ electron = "up" /\ ~quitting
    /\ Stop
    /\ quitting' = TRUE /\ how' = "quit" /\ held' = HeldQuit
    /\ renderer' = IF renderer = "up" THEN "gone" ELSE renderer
    /\ UNCHANGED <<electron, listener, accepted, bridge, run, ask, answered,
                   shell, log, queue, seen, rxq, replied, sent, early>>

\* lost(): the socket or the process ended. With a window it shows "offline";
\* with none it calls app.exit(1), held like a quit until the bridge exits.
Lost ==
    /\ electron = "up" /\ ~closing
    /\ (ws = "closed" \/ bridge = "dead")
    /\ Stop
    /\ quitting' = (renderer # "up")
    /\ how' = IF renderer # "up" THEN "exit" ELSE how
    /\ held' = IF renderer # "up" THEN HeldQuit ELSE held
    /\ UNCHANGED <<electron, renderer, listener, accepted, bridge, run, ask,
                   answered, shell, log, queue, seen, rxq, replied, sent, early>>

WsDrop ==
    /\ ws = "open"
    /\ ws' = "closed"
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, timer, listener,
                   accepted, bridge, run, ask, answered, shell, log, queue, seen, ext>>

\* Electron's process ends. A held quit ends only once the bridge has.
ElectronExit ==
    /\ electron = "up" /\ quitting
    /\ held => bridge = "dead"
    /\ electron' = "gone" /\ renderer' = IF renderer = "up" THEN "gone" ELSE renderer
    /\ timer' = FALSE /\ stdin' = "eof"
    /\ ws' = IF ws = "open" THEN "closed" ELSE ws
    /\ UNCHANGED <<closing, quitting, listener, accepted, bridge, run, ask,
                   answered, shell, log, queue, seen, ext>>

ElectronCrash ==
    /\ electron = "up"
    /\ electron' = "gone" /\ renderer' = IF renderer = "up" THEN "gone" ELSE renderer
    /\ timer' = FALSE /\ stdin' = "eof" /\ how' = "crash"
    /\ ws' = IF ws = "open" THEN "closed" ELSE ws
    /\ UNCHANGED <<closing, quitting, listener, accepted, bridge, run, ask,
                   answered, shell, log, queue, seen, held, rxq, replied, sent, early>>

KillTimer ==
    /\ timer /\ electron = "up" /\ bridge \in Alive
    /\ bridge' = "dead" /\ listener' = FALSE /\ Reap /\ timer' = FALSE
    /\ ws' = IF ws = "open" THEN "closed" ELSE ws
    /\ UNCHANGED <<electron, closing, quitting, renderer, stdin, accepted,
                   answered, log, queue, seen, ext>>

Next ==
    \/ Listen \/ NoLauncher \/ ConnectTimeout \/ Notice \/ Teardown \/ Hang \/ BridgeCrash
    \/ \E w \in Who : Connect(w)
    \/ StartRun \/ Deliver \/ OpenWindow
    \/ \E a \in Asks : Ask(a) \/ \E d \in {"allowed", "denied"} : Answer(a, d)
    \/ \E p \in Shells : OpenShell(p) \/ CloseShell(p)
    \/ \E t \in Turns : Emit(t) \/ Reply(t)
    \/ SelReply
    \/ Quit \/ Lost \/ WsDrop \/ ElectronExit \/ ElectronCrash \/ KillTimer

Fairness ==
    /\ WF_vars(Listen) /\ WF_vars(NoLauncher) /\ WF_vars(ConnectTimeout) /\ WF_vars(Notice)
    /\ WF_vars(Teardown) /\ WF_vars(ElectronExit) /\ WF_vars(KillTimer)
    /\ WF_vars(Lost)

Spec == Init /\ [][Next]_vars /\ Fairness

\* ---- safety -----------------------------------------------------------------
\* Only Electron, holding the credential and sending no Origin, ever connects.
OnlyElectron == accepted \subseteq {"electron"}
\* Once a client is in, nothing else can reach the port.
ListenerOneShot == ws # "none" => ~listener
\* Fail closed: a card is allowed only by the person's answer over the live socket;
\* every other way a card ends (teardown, crash, kill) is a deny.
AllowNeedsAnswer == \A a \in Asks : ask[a] = "allowed" => answered[a] = "live"
\* A dead engine leaves no card waiting, no agent running and no shell.
DeadLeavesNothing ==
    bridge = "dead" =>
        /\ run # "live"
        /\ \A a \in Asks : ask[a] # "pending"
        /\ \A p \in Shells : shell[p] # "live"
\* Each turn's events reach the window in the order emitted, none twice.
IsSubseq(s, t) ==
    \E f \in [1..Len(s) -> 1..Len(t)] :
        /\ \A i \in 1..Len(s) : s[i] = t[f[i]]
        /\ \A i, j \in 1..Len(s) : i < j => f[i] < f[j]
InOrder == IsSubseq(seen, log)
PerTurnMonotonic ==
    \A i, j \in 1..Len(seen) : i < j /\ seen[i][1] = seen[j][1] => seen[i][2] < seen[j][2]
\* A reply goes on the socket after every event its turn emitted before it.
ReplyAfterItsEvents == ~early
\* A quit, or app.exit from lost(), never ends Electron while the bridge runs.
QuitWaitsForBridge == (electron = "gone" /\ how \in {"quit", "exit"}) => bridge = "dead"

\* ---- liveness ---------------------------------------------------------------
\* Losing the socket, or Electron, always ends the engine and all it owns.
LossEndsBridge == (ws = "closed") ~> (bridge = "dead")
NoOrphanBridge == (electron = "gone") ~> (bridge = "dead")
\* After a quit, the bridge always ends (the Wave 1 orphan, with HangPossible).
QuitLeavesNoOrphan == (electron = "gone" /\ how \in {"quit", "exit"}) ~> (bridge = "dead")
\* A quit always ends Electron: a held one waits at most for the kill timer.
QuitEnds == quitting ~> (electron = "gone")
=============================================================================
