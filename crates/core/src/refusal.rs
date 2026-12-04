//! What an agent is told when its call is refused at the tool boundary (W3): one message of two
//! parts — what happened, in one sentence naming the refused thing, then what to do next, in one
//! sentence (who can change it, where). No stack text, no "error:" prefix, at most [`MAX`] bytes,
//! no middle dot (rule 6). The kinds live in the `refusal_kinds!` table: a kind added there with no
//! `message` arm or no `sample` does not compile, so every refusal kind has a message.

use crate::approval::Mode;

/// The longest a refusal reads, in bytes.
pub const MAX: usize = 240;

/// Declares [`Refusal`]'s variants and the fieldless [`RefusalKind`] set from one list, so the
/// table checks derive the kinds (`RefusalKind::ALL`) instead of a second list to keep in step.
macro_rules! refusal_kinds {
    ($( $(#[$doc:meta])* $v:ident $( { $($f:ident : $t:ty),* $(,)? } )? $( ( $inner:ty ) )? ),+ $(,)?) => {
        /// Why a call was refused at the boundary: one variant per kind.
        #[derive(Debug, Clone, PartialEq)]
        pub enum Refusal {
            $( $(#[$doc])* $v $( { $($f : $t),* } )? $( ( $inner ) )? ),+
        }
        /// The refusal kinds, one per [`Refusal`] variant, declared in the same `refusal_kinds!` list.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum RefusalKind {
            $( $(#[$doc])* $v ),+
        }
        impl RefusalKind {
            /// Every kind, in [`Refusal`]'s order.
            pub const ALL: &[RefusalKind] = &[$( RefusalKind::$v ),+];
            /// One refusal of this kind, for the table checks; a new kind needs a row in
            /// [`Refusal::sample`] to compile.
            pub fn sample(self) -> Refusal {
                Refusal::sample(self)
            }
        }
    };
}

refusal_kinds! {
    /// p7: the workspace policy's `highest_mode` capped the run's mode, and the ask that cap forced
    /// went unanswered. `cap` is the ceiling it applied, `what` the call that did not run.
    PolicyCeiling { cap: Mode, what: String },
    /// `name` (an agent, a plugin, a connector or a tool) is not on `list`'s allow list — the
    /// workspace policy's, or a setup's tool list; `fix` says who can add it and where.
    NotAllowed { what: &'static str, name: String, list: String, fix: String },
    /// A person answered the ask with no. `what` is the call that did not run.
    Declined { what: String },
    /// The ask went unanswered: its hold ran out, or nobody could be asked.
    TimedOut { what: String },
    /// A run's limits forbid the call's class ([`Forbidden`]).
    ModeForbids(Forbidden),
    /// `key`, a secret the `connector`'s server needs, is not in the credential store.
    MissingSecret { connector: String, key: String },
    /// The harness did not accept the request: the run is unknown or closed, or its secret did not
    /// match.
    RelayNotAccepted,
    /// The app's hub never seated the run ([`crate::approval::ApprovalHub::refuse_unseated`]): no start gave it a mode,
    /// so nothing it asks runs.
    Unseated,
    /// Refused for a cause the wire does not carry (a bare `Decision` from a harness or socket).
    Refused { what: String },
}

/// The run limits [`Refusal::ModeForbids`] names.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Forbidden {
    /// A read-only Pilot may only read, search and run the project's checks.
    ReadOnlyPilot,
    /// A run nobody is at may not change the person's data.
    NobodyAtRun,
    /// A run that never asks refuses at once what it would ask about.
    NeverAsks,
    /// Computer use nobody can approve (an unattended run, a peer's).
    ComputerUse,
}

impl Forbidden {
    /// Every limit, in enum order.
    pub const ALL: &[Forbidden] = &[
        Forbidden::ReadOnlyPilot,
        Forbidden::NobodyAtRun,
        Forbidden::NeverAsks,
        Forbidden::ComputerUse,
    ];
}

impl Refusal {
    /// An agent the workspace policy's `allowed_agents` does not list.
    pub fn agent(agent: &str) -> Refusal {
        Self::policy("agent", agent)
    }
    /// A plugin the workspace policy's `allowed_plugins` does not list.
    pub fn plugin(plugin: &str) -> Refusal {
        Self::policy("plugin", plugin)
    }
    /// A connector the workspace policy's `allowed_connectors` does not list.
    pub fn connector(connector: &str) -> Refusal {
        Self::policy("connector", connector)
    }
    fn policy(what: &'static str, name: &str) -> Refusal {
        Refusal::NotAllowed {
            what,
            name: name.into(),
            list: "workspace policy".into(),
            fix: "A workspace admin can add it in the workspace's policy.".into(),
        }
    }
    /// A tool outside the running setup's list; the fix names the list's own tools.
    pub fn setup_tool(setup: &str, tool: &str, tools: &[String]) -> Refusal {
        Refusal::NotAllowed {
            what: "tool",
            name: tool.into(),
            list: format!("setup {}", short(setup, 32)),
            fix: format!("Use one of its tools: {}.", short(&tools.join(", "), 64)),
        }
    }
    /// A connector's stored grant does not allow `tool`; the person can grant it.
    pub fn connector_tool(connector: &str, tool: &str) -> Refusal {
        Refusal::NotAllowed {
            what: "tool",
            name: tool.into(),
            list: format!("{} connector", short(connector, 32)),
            fix: "Ask the person to allow it in Settings > Connectors.".into(),
        }
    }
    /// The person's no to `what`.
    pub fn declined(what: impl Into<String>) -> Refusal {
        Refusal::Declined { what: what.into() }
    }
    /// The ask nobody answered in time.
    pub fn timed_out(what: impl Into<String>) -> Refusal {
        Refusal::TimedOut { what: what.into() }
    }
    /// `key`, a secret of `connector`, not in the credential store.
    pub fn connector_secret(connector: &str, key: &str) -> Refusal {
        Refusal::MissingSecret {
            connector: connector.into(),
            key: key.into(),
        }
    }
    /// A bare deny the why did not travel with.
    pub fn refused(what: impl Into<String>) -> Refusal {
        Refusal::Refused { what: what.into() }
    }
    /// One refusal of `kind`; each [`RefusalKind::sample`] row lands here.
    fn sample(kind: RefusalKind) -> Refusal {
        match kind {
            RefusalKind::PolicyCeiling => Refusal::PolicyCeiling {
                cap: Mode::Ask,
                what: "Bash: make deploy".into(),
            },
            RefusalKind::NotAllowed => Refusal::connector("c-demo"),
            RefusalKind::Declined => Refusal::declined("Bash: make deploy"),
            RefusalKind::TimedOut => Refusal::timed_out("Bash: make deploy"),
            RefusalKind::ModeForbids => Refusal::ModeForbids(Forbidden::ReadOnlyPilot),
            RefusalKind::MissingSecret => Refusal::connector_secret("Gmail", "GMAIL_TOKEN"),
            RefusalKind::RelayNotAccepted => Refusal::RelayNotAccepted,
            RefusalKind::Unseated => Refusal::Unseated,
            RefusalKind::Refused => Refusal::refused("Bash"),
        }
    }
    /// The one message of this kind: what happened naming the refused thing, then what to do next
    /// (who can change it, where). At most [`MAX`] bytes, no "error" prefix, no middle dot.
    pub fn message(&self) -> String {
        match self {
            Refusal::PolicyCeiling { cap, what } => format!(
                "The workspace policy caps this run at {}, so {} waited for approval nobody gave and did not run. A workspace admin can change the policy.",
                mode_name(*cap),
                short(what, 60)
            ),
            Refusal::NotAllowed {
                what,
                name,
                list,
                fix,
            } => format!(
                "The {} does not allow the {} {}, so it did not run. {}",
                short(list, 48),
                what,
                short(name, 64),
                fix
            ),
            Refusal::Declined { what } => format!(
                "The person did not allow {}. Only they can allow it; ask again or carry on without it.",
                short(what, 96)
            ),
            Refusal::TimedOut { what } => format!(
                "Nobody can approve {} now, so it did not run. Make file changes inside the project with your Edit or Write tools, run tests with the project's own test command, and carry on with the task.",
                short(what, 40)
            ),
            Refusal::ModeForbids(f) => match f {
                Forbidden::ReadOnlyPilot => crate::approval::READ_ONLY_PILOT.to_string(),
                Forbidden::NobodyAtRun => "Nobody is at this run, so the call did not run: it may read the person's data, not change it. Keep to reads; the person can run it attended.".to_string(),
                Forbidden::NeverAsks => "This run never asks, so the call did not run. The person can allow the class in the chat's rules or mode.".to_string(),
                Forbidden::ComputerUse => "Nobody can approve computer use for this run, so the call did not run. The person can grant the app in a run they are at.".to_string(),
            },
            Refusal::MissingSecret { connector, key } => format!(
                "The secret {} of the {} connector is not in the credential store, so it did not run. Add it again in Settings > Connectors.",
                short(key, 48),
                short(connector, 48)
            ),
            Refusal::RelayNotAccepted => "The harness did not accept the request: the run is unknown or closed, or its secret did not match. Start the turn again from the app.".to_string(),
            Refusal::Unseated => "Nova never started this run, so the call did not run. Start the turn again.".to_string(),
            Refusal::Refused { what } => format!(
                "Sequence refused {}, so it did not run. Ask the person in the chat why, or carry on without it.",
                short(what, 96)
            ),
        }
    }
}

/// A mode's name inside a message.
fn mode_name(m: Mode) -> &'static str {
    match m {
        Mode::Ask => "Ask",
        Mode::Edits => "Accept edits",
        Mode::Auto => "Auto",
        Mode::Skip => "Skip",
    }
}

/// A name inside a refusal, control characters out and cut to `n` bytes so the message stays under
/// [`MAX`].
fn short(s: &str, n: usize) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    if s.len() <= n {
        return s;
    }
    let mut end = n;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    s[..end].trim_end().to_string()
}

/// Is `m` in refusal shape — two sentences (what happened, then what to do), no "error" prefix, at
/// most [`MAX`] bytes, no middle dot? Every [`Refusal::message`] row passes it; a message that
/// misses its what-to-do part fails.
pub fn check(m: &str) -> Result<(), &'static str> {
    if m.len() > MAX {
        return Err("over 240 bytes");
    }
    if m.contains('\u{b7}') {
        return Err("a middle dot");
    }
    if m.to_ascii_lowercase().starts_with("error") {
        return Err("an error prefix");
    }
    let m = m.trim_end();
    if !m.ends_with('.') || !m[..m.len() - 1].contains(". ") {
        return Err("one sentence, not two");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One named part of a message's shape the per-kind tests share: in shape, at most the byte
    /// ceiling, and naming what it must.
    fn told(m: &str, names: &[&str]) {
        assert!(check(m).is_ok(), "{m}");
        for n in names {
            assert!(m.contains(n), "{m:?} names {n}");
        }
    }

    #[test]
    fn policy_ceiling_refusal_says_what_happened_and_what_to_do() {
        let m = Refusal::PolicyCeiling {
            cap: Mode::Ask,
            what: "Bash: make deploy".into(),
        }
        .message();
        told(
            &m,
            &[
                "Bash: make deploy",
                "workspace policy",
                "did not run",
                "admin",
            ],
        );
    }

    #[test]
    fn not_allowed_refusal_says_what_happened_and_what_to_do() {
        for (r, names) in [
            (
                Refusal::agent("codex"),
                vec!["agent codex", "did not run", "admin"],
            ),
            (
                Refusal::plugin("p-slack"),
                vec!["plugin p-slack", "did not run", "admin"],
            ),
            (
                Refusal::connector("c-gmail"),
                vec!["connector c-gmail", "did not run", "admin"],
            ),
            (
                Refusal::setup_tool("reviewer", "Bash", &["Read".into(), "Write".into()]),
                vec!["tool Bash", "did not run", "Read, Write"],
            ),
        ] {
            told(&r.message(), &names);
        }
    }

    #[test]
    fn declined_refusal_says_what_happened_and_what_to_do() {
        let m = Refusal::declined("Bash: make deploy").message();
        told(
            &m,
            &[
                "did not allow",
                "Bash: make deploy",
                "Only they can allow it",
            ],
        );
    }

    #[test]
    fn timed_out_refusal_says_what_happened_and_what_to_do() {
        let m = Refusal::timed_out("Bash: make deploy").message();
        told(&m, &["Bash: make deploy", "did not run", "carry on"]);
        // "this" reads as before, so an existing literal keeps its text ([`NOBODY_TO_ASK`]).
        assert_eq!(
            Refusal::timed_out("this").message(),
            crate::approval::NOBODY_TO_ASK
        );
    }

    #[test]
    fn mode_forbids_refusal_says_what_happened_and_what_to_do() {
        for f in Forbidden::ALL {
            let m = Refusal::ModeForbids(*f).message();
            told(&m, &["did not run", ". "]);
        }
    }

    #[test]
    fn missing_secret_refusal_says_what_happened_and_what_to_do() {
        let m = Refusal::connector_secret("Gmail", "GMAIL_TOKEN").message();
        told(
            &m,
            &[
                "GMAIL_TOKEN",
                "Gmail",
                "did not run",
                "Settings > Connectors",
            ],
        );
    }

    #[test]
    fn relay_not_accepted_refusal_says_what_happened_and_what_to_do() {
        let m = Refusal::RelayNotAccepted.message();
        told(&m, &["did not accept", "Start the turn again"]);
    }

    #[test]
    fn every_refusal_kind_has_a_message() {
        for kind in RefusalKind::ALL {
            let m = kind.sample().message();
            told(&m, &[". "]);
        }
        for f in Forbidden::ALL {
            told(&Refusal::ModeForbids(*f).message(), &[". "]);
        }
    }

    #[test]
    fn a_message_missing_its_what_to_do_part_fails_the_check() {
        assert!(check("The person said no.").is_err());
        assert!(check("").is_err());
        assert!(check("error: refused. Ask again.").is_err());
        assert!(check(&format!("{}. Do this.", "x".repeat(300))).is_err());
    }
}
