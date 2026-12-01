# Formal specs

Model checks and proofs of three state machines, each grounded in the Rust it names in its header. This is a nightly or manual check, not part of the per-ticket gate (`verify.mjs touched` never runs it).

| File | What it checks |
|---|---|
| `SlotLifecycle.tla` | builder slots over the ticket line: one ticket per slot, the cap, a landed ticket stays landed, a red result frees its slot |
| `Approvals.tla` | Ask, Auto and Skip in `ApprovalHub`: a run capped at Auto is never judged in Skip, a late answer is dropped, what Skip still asks for |
| `ProviderFallback.tla` | one turn's failover: switches only after the old session closed, only to another provider, an empty graph ends in a visible error |
| `lean/Approval.lean` | proofs over `policy` and `effective_mode`: Skip asks only for destructive and computer-use calls, Auto never yields Skip |

Run it:

```
TLA2TOOLS=/path/to/tla2tools.jar node scripts/formal-check.mjs
```

It needs `java` (TLC from github.com/tlaplus/tlaplus releases, tested with v1.7.4) and `lake` from elan (Lean v4.35.0, pinned in `lean/lean-toolchain`) on PATH. Exit 0 is every spec and proof passing, 1 a counterexample or failed proof (printed), 2 a missing tool.

Rules each spec defines but its `.cfg` does not check, because the code on main breaks them (TLC prints the counterexample when added as an `INVARIANT`):

- `Approvals` `SkipNoCard`: Skip still shows a card for destructive, computer-use and first connector calls; there is no second pass on main.
- `ProviderFallback` `NoRevisitInOneTurn`: "Switch now" in a pause skips only limited providers, so one that crashed or failed to open is tried again.
- `SlotLifecycle` with `RepoKnown = FALSE`: `seqd ticket hygiene` without `--repo`, or a git error, reopens a landed ticket.
