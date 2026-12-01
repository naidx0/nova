-- policy and effective_mode of crates/core/src/approval.rs and crates/core/src/profiles.rs.
inductive Mode | ask | auto | skip
  deriving DecidableEq

inductive Class | read | edit | safeTerm | term | web | destructive | control | connector
  deriving DecidableEq

inductive Policy | allow | ask
  deriving DecidableEq

def policy : Mode → Class → Policy
  | _, .destructive | _, .control => .ask
  | _, .read => .allow
  | .skip, _ => .allow
  | .auto, .edit | .auto, .safeTerm => .allow
  | _, _ => .ask

def Mode.rank : Mode → Nat
  | .ask => 0
  | .auto => 1
  | .skip => 2

def effectiveMode (chat : Mode) : Option Mode → Mode
  | some s => if s.rank < chat.rank then s else chat
  | none => chat

theorem skip_yields_no_card (c : Class) (h1 : c ≠ .destructive) (h2 : c ≠ .control) :
    policy .skip c = .allow := by
  cases c <;> simp_all [policy]

theorem skip_still_asks_for_destructive : policy .skip .destructive = .ask := rfl

theorem auto_never_returns_skip (chat : Mode) : effectiveMode chat (some .auto) ≠ .skip := by
  cases chat <;> decide

theorem auto_allows_only_what_skip_allows (c : Class) (h : policy .auto c = .allow) :
    policy .skip c = .allow := by
  cases c <;> simp_all [policy]
