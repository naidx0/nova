-- Formal proofs for Nova v2 Remote Pilot execution, ACP cancel-vs-permission resolution,
-- approval ceiling monotonicity, and idempotent outbound queue invariants.
namespace RemotePilot

inductive Mode where
  | ask
  | auto
  | skip
  deriving DecidableEq

def Mode.rank : Mode → Nat
  | .ask => 0
  | .auto => 1
  | .skip => 2

def stricterMode (a b : Mode) : Mode :=
  if a.rank <= b.rank then a else b

def effectiveCeiling (localCeiling requested : Mode) : Mode :=
  stricterMode localCeiling requested

theorem rank_stricter_left (a b : Mode) :
    (stricterMode a b).rank <= a.rank := by
  cases a <;> cases b <;> decide

theorem rank_stricter_right (a b : Mode) :
    (stricterMode a b).rank <= b.rank := by
  cases a <;> cases b <;> decide

theorem ceiling_never_escalates (localCeiling requested : Mode) :
    (effectiveCeiling localCeiling requested).rank <= localCeiling.rank :=
  rank_stricter_left localCeiling requested

theorem ceiling_respects_request (localCeiling requested : Mode) :
    (effectiveCeiling localCeiling requested).rank <= requested.rank :=
  rank_stricter_right localCeiling requested

theorem ask_ceiling_locks_to_ask (requested : Mode) :
    effectiveCeiling .ask requested = .ask := by
  cases requested <;> rfl

inductive ExecPhase where
  | idle
  | running
  | awaitingPerm
  | done
  | cancelled
  deriving DecidableEq

structure RunState where
  phase : ExecPhase
  permPending : Bool
  cancelRequested : Bool
  executedUnapproved : Bool
  execCount : Nat
  ownerOnline : Bool
  resultQueued : Bool
  deriving DecidableEq

def stepCancel (s : RunState) : RunState :=
  match s.phase with
  | .running | .awaitingPerm =>
      { s with
        phase := .cancelled
        permPending := false
        cancelRequested := true
        resultQueued := true }
  | .idle =>
      { s with
        phase := .cancelled
        permPending := false
        cancelRequested := true }
  | .done => s
  | .cancelled =>
      { s with
        permPending := false
        cancelRequested := true }

def stepApprove (s : RunState) : RunState :=
  if s.phase = .awaitingPerm && s.permPending && !s.cancelRequested then
    { s with phase := .running, permPending := false }
  else
    s

def stepFinish (s : RunState) : RunState :=
  if s.phase = .running && !s.permPending && !s.cancelRequested then
    { s with phase := .done, resultQueued := true }
  else
    s

theorem cancel_clears_pending_perm (s : RunState)
    (h_done : s.phase = .done → s.permPending = false) :
    (stepCancel s).permPending = false := by
  cases h : s.phase <;> simp [stepCancel, h]
  exact h_done h

theorem cancel_wins_over_late_approve (s : RunState)
    (h_done : s.phase = .done → s.permPending = false) :
    (stepApprove (stepCancel s)).permPending = false ∧
      (stepApprove (stepCancel s)).executedUnapproved = s.executedUnapproved ∧
      (stepApprove (stepCancel s)).execCount = s.execCount := by
  cases h : s.phase <;> simp [stepCancel, stepApprove, h]
  exact h_done h

theorem offline_target_completes (s : RunState)
    (h_run : s.phase = .running)
    (h_perm : s.permPending = false)
    (h_cancel : s.cancelRequested = false) :
    (stepFinish { s with ownerOnline := false }).phase = .done ∧
      (stepFinish { s with ownerOnline := false }).resultQueued = true := by
  simp [stepFinish, h_run, h_perm, h_cancel]

def queueAck (acked : Nat) (xs : List Nat) : List Nat :=
  xs.filter (fun x => x != acked)

theorem ack_preserves_other_unacked (acked other : Nat) (xs : List Nat)
    (h_neq : other ≠ acked) (h_in : other ∈ xs) :
    other ∈ queueAck acked xs := by
  simp [queueAck]
  exact ⟨h_in, h_neq⟩

def applyEnvelope (seen : Bool) (count : Nat) : Bool × Nat :=
  if seen then (true, count) else (true, count + 1)

theorem dedupe_never_double_runs (count : Nat) :
    (applyEnvelope true count).2 = count := rfl

theorem first_delivery_runs_once :
    (applyEnvelope false 0) = (true, 1) ∧
      (applyEnvelope true (applyEnvelope false 0).2) = (true, 1) := by
  simp [applyEnvelope]


-- TLA EnvelopeIdentity, GuestFailClosed, and NoSilentPermissionChange, in miniature.
-- Definitional obligations only. Not a refinement of the Rust runner.

inductive PilotUid where
  | present
  deriving DecidableEq

def mayExecute (pilot : Option PilotUid) : Bool :=
  pilot.isSome

theorem may_execute_iff_pilot_present (pilot : Option PilotUid) :
    mayExecute pilot = pilot.isSome := rfl

theorem present_uid_may_execute :
    mayExecute (some PilotUid.present) = true := rfl

theorem stripped_uid_may_not_execute :
    mayExecute (none : Option PilotUid) = false := rfl

inductive Seat where
  | owner
  | guest
  deriving DecidableEq

def seatMayRunTools : Seat → Bool
  | .owner => true
  | .guest => false

theorem owner_may_run_tools : seatMayRunTools .owner = true := rfl

theorem guest_cannot_run_tools : seatMayRunTools .guest = false := rfl

/-- Out-of-band metadata is not an input. Effective mode stays the ceiling min. -/
def effectiveAfterRace (asked ceiling : Mode) (_stale : Option Mode) : Mode :=
  effectiveCeiling ceiling asked

theorem stale_metadata_same_rank (asked ceiling : Mode) (a b : Option Mode) :
    effectiveAfterRace asked ceiling a = effectiveAfterRace asked ceiling b := rfl

theorem race_respects_ceiling (asked ceiling : Mode) (_stale : Option Mode) :
    (effectiveAfterRace asked ceiling _stale).rank <= ceiling.rank := by
  unfold effectiveAfterRace
  exact ceiling_never_escalates ceiling asked

theorem race_respects_asked (asked ceiling : Mode) (_stale : Option Mode) :
    (effectiveAfterRace asked ceiling _stale).rank <= asked.rank := by
  unfold effectiveAfterRace
  exact ceiling_respects_request ceiling asked

end RemotePilot
