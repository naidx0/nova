-- Mode::rank and ApprovalHub.request_why (crates/core/src/approval.rs,
-- crates/core/src/profiles.rs effective_mode).
--
-- Ranks are Ask 0, Edits 1, Auto 2, Skip 3. effectiveMode keeps the lower rank.
-- requestWhy does not take a mode: request_why allows an attended Skip `rm`
-- with no card (approval_hub_skip_generated_destructive_commands_run_without_asking).
--
-- `blocked` is a call only_reads refuses, other than Bash rm (`destructive`).
-- `computer` is computer-use after only_reads returned None. A read-only Pilot's
-- computer refusal is `blocked`. `team` and `harness` are the peer exceptions
-- after only_reads returned None.
inductive Mode
  | ask
  | edits
  | auto
  | skip
  deriving DecidableEq

inductive Seat
  | attended
  | device
  | unattended
  | declining
  | peer
  | held
  deriving DecidableEq

inductive Call
  | ordinary
  | destructive
  | blocked
  | computer
  | vendor
  | planExit
  | team
  | harness
  deriving DecidableEq

inductive Outcome
  | deny
  | allow
  | card
  deriving DecidableEq

def Mode.rank : Mode → Nat
  | .ask => 0
  | .edits => 1
  | .auto => 2
  | .skip => 3

def effectiveMode (chat : Mode) : Option Mode → Mode
  | some s => if s.rank < chat.rank then s else chat
  | none => chat

def isQuestion : Call → Bool
  | .vendor | .planExit => true
  | _ => false

def onlyReadsDenies (readsOnly : Bool) (call : Call) : Bool :=
  readsOnly && (call == .blocked || call == .destructive)

/-- Peer, and not `mcp__seq__team`, and not `harness_asks_owner`. -/
def friend (seat : Seat) (call : Call) : Bool :=
  seat == .peer && call != .team && call != .harness

/-- The branches of `ApprovalHub::request_why`, in that order. -/
def requestWhy (seated : Bool) (seat : Seat) (readsOnly : Bool) (call : Call) : Outcome :=
  if seated == false then .deny
  else if call == .computer && seat != .attended && seat != .device then .deny
  else if isQuestion call == false && onlyReadsDenies readsOnly call then .deny
  else if isQuestion call && (seat == .unattended || seat == .declining) then .deny
  else if isQuestion call == false && friend seat call == false then .allow
  else .card

theorem rank_matches_mode_rank :
    Mode.ask.rank = 0 ∧ Mode.edits.rank = 1 ∧ Mode.auto.rank = 2 ∧ Mode.skip.rank = 3 := by
  decide

theorem effective_rank_le_chat (chat : Mode) (setup : Option Mode) :
    (effectiveMode chat setup).rank ≤ chat.rank := by
  cases setup with
  | none => cases chat <;> decide
  | some ceiling => cases chat <;> cases ceiling <;> decide

theorem effective_rank_le_setup (chat ceiling : Mode) :
    (effectiveMode chat (some ceiling)).rank ≤ ceiling.rank := by
  cases chat <;> cases ceiling <;> decide

theorem auto_never_returns_skip (chat : Mode) : effectiveMode chat (some .auto) ≠ .skip := by
  cases chat <;> decide

theorem edits_ceiling_never_returns_skip (chat : Mode) :
    effectiveMode chat (some .edits) ≠ .skip := by
  cases chat <;> decide

theorem ask_ceiling_never_returns_skip (chat : Mode) :
    effectiveMode chat (some .ask) ≠ .skip := by
  cases chat <;> decide

theorem edits_lowers_skip : effectiveMode .skip (some .edits) = .edits := rfl

theorem auto_does_not_lower_edits : effectiveMode .edits (some .auto) = .edits := rfl

theorem unseated_denies (seat : Seat) (readsOnly : Bool) (call : Call) :
    requestWhy false seat readsOnly call = .deny := rfl

theorem computer_denies_off_own_seat (seat : Seat) (readsOnly : Bool)
    (h1 : seat ≠ .attended) (h2 : seat ≠ .device) :
    requestWhy true seat readsOnly .computer = .deny := by
  cases seat <;> cases readsOnly <;> simp_all [requestWhy]

theorem computer_allows_attended :
    requestWhy true .attended false .computer = .allow := rfl

theorem computer_allows_device :
    requestWhy true .device false .computer = .allow := rfl

theorem reads_only_denies_blocked (seat : Seat) :
    requestWhy true seat true .blocked = .deny := by
  cases seat <;> rfl

theorem reads_only_denies_destructive (seat : Seat) :
    requestWhy true seat true .destructive = .deny := by
  cases seat <;> rfl

theorem nobody_denies_a_question (readsOnly : Bool) (call : Call) (hq : isQuestion call = true) :
    requestWhy true .unattended readsOnly call = .deny ∧
      requestWhy true .declining readsOnly call = .deny := by
  cases readsOnly <;> cases call <;> simp_all [requestWhy, isQuestion]

theorem vendor_or_plan_exit_cards (seat : Seat) (readsOnly : Bool) (call : Call)
    (hq : isQuestion call = true) (h1 : seat ≠ .unattended) (h2 : seat ≠ .declining) :
    requestWhy true seat readsOnly call = .card := by
  cases seat <;> cases readsOnly <;> cases call <;> simp_all [requestWhy, isQuestion]

theorem own_run_allows (seat : Seat) (readsOnly : Bool) (call : Call)
    (hseat : seat ≠ .peer) (hq : isQuestion call = false) (hc : call ≠ .computer)
    (hb : onlyReadsDenies readsOnly call = false) :
    requestWhy true seat readsOnly call = .allow := by
  cases seat <;> cases readsOnly <;> cases call <;> simp_all [requestWhy, isQuestion, onlyReadsDenies, friend]

/-- Attended Skip `rm` allows with no card. Mode is not an argument. -/
theorem skip_destructive_allows_without_a_card :
    requestWhy true .attended false .destructive = .allow := rfl

theorem peer_cards (readsOnly : Bool) (call : Call)
    (hq : isQuestion call = false) (hex : call ≠ .team) (hh : call ≠ .harness)
    (hc : call ≠ .computer) (hb : onlyReadsDenies readsOnly call = false) :
    requestWhy true .peer readsOnly call = .card := by
  cases readsOnly <;> cases call <;> simp_all [requestWhy, isQuestion, onlyReadsDenies, friend]

theorem peer_team_and_harness_allow (readsOnly : Bool) :
    requestWhy true .peer readsOnly .team = .allow ∧
      requestWhy true .peer readsOnly .harness = .allow := by
  cases readsOnly <;> exact ⟨rfl, rfl⟩
