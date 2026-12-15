--------------------------- MODULE BridgeSessionHung ---------------------------
(* BridgeSession with a teardown that may block forever (HangPossible TRUE):  *)
(* the Wave 1 counterexample, where Electron quit first and its 3 s kill died *)
(* with it, leaving seq-bridge running and holding the instance lock. With    *)
(* the held quit, a quit waits for the bridge, and the kill timer bounds the   *)
(* wait, and so does app.exit from lost() before a window exists. A crash of *)
(* Electron waits for nothing: it can still orphan a hung bridge (README.md). *)
EXTENDS BridgeSession
=============================================================================
