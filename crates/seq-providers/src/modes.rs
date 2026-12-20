//! The permission modes each agent CLI offers, as data: their ids in the CLI's own words, the one a run takes when
//! the person picks none, and how a pick reaches the run ([`apply`]). Nova adds no permission layer: the default is
//! each CLI's full-auto mode, and any other mode is the CLI's own, set by its own flag or protocol call (Claude Code
//! `--permission-mode`, Codex `approvalPolicy` and `sandbox` on `thread/start`, ACP `session/set_mode`).

use crate::{transport_for, SessionSpec, Transport};
use sequence_core::sync::Mutex;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::OnceLock;

/// What kind of mode it is, for the glyph and ink a view gives it. An ACP agent's own modes are `Other`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModeKind {
    /// Asks before it edits or runs anything.
    Ask,
    /// Edits on its own, asks before commands.
    Edits,
    /// Reads and plans, changes nothing.
    Plan,
    /// The CLI decides what is safe and asks about the rest.
    Auto,
    /// Reads, never writes.
    ReadOnly,
    /// Never asks: the full-auto mode Nova runs by default.
    Full,
    /// An ACP agent's own mode, as it named it.
    Other,
}

/// One mode a CLI offers: its id in the CLI's own words, its name and one line on what it does.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeOption {
    pub id: String,
    pub label: String,
    pub detail: String,
    pub kind: ModeKind,
}

/// The modes a provider offers, in the order its CLI cycles them (Shift+Tab), and the one a run takes by default.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ProviderModes {
    pub provider: String,
    pub modes: Vec<ModeOption>,
    pub default: String,
}

impl ProviderModes {
    pub fn has(&self, id: &str) -> bool {
        self.modes.iter().any(|m| m.id == id)
    }

    /// The mode after `current`, wrapping, as Shift+Tab moves in the CLI. A mode it does not offer moves from the
    /// default.
    pub fn next(&self, current: &str) -> &str {
        let at = self
            .modes
            .iter()
            .position(|m| m.id == current)
            .or_else(|| self.modes.iter().position(|m| m.id == self.default))
            .unwrap_or(0);
        self.modes
            .get((at + 1) % self.modes.len().max(1))
            .map_or(self.default.as_str(), |m| m.id.as_str())
    }
}

fn opt(id: &str, label: &str, detail: &str, kind: ModeKind) -> ModeOption {
    ModeOption {
        id: id.into(),
        label: label.into(),
        detail: detail.into(),
        kind,
    }
}

/// The modes `provider`'s CLI offers. Claude Code and Codex list their own; an ACP agent's are the ones its last
/// session answer advertised on this computer ([`remember_advertised`], [`probe_acp`], model discovery), none before
/// any of those; Pi has no permission system, so none.
pub fn provider_modes(provider: &str) -> Option<ProviderModes> {
    let (modes, default) = match transport_for(provider) {
        Transport::ClaudeStreamJson => (
            vec![
                opt(
                    "default",
                    "Ask",
                    "Asks before it edits or runs anything",
                    ModeKind::Ask,
                ),
                opt(
                    "acceptEdits",
                    "Accept edits",
                    "Edits on its own, asks before commands",
                    ModeKind::Edits,
                ),
                opt(
                    "plan",
                    "Plan",
                    "Reads and plans, changes nothing",
                    ModeKind::Plan,
                ),
                opt(
                    "auto",
                    "Auto",
                    "Claude approves safe actions, asks about the rest",
                    ModeKind::Auto,
                ),
                opt("bypassPermissions", "Bypass", "Never asks", ModeKind::Full),
            ],
            "bypassPermissions",
        ),
        Transport::CodexAppServer => (
            vec![
                opt(
                    "read-only",
                    "Read only",
                    "Reads, asks before it writes or runs anything",
                    ModeKind::ReadOnly,
                ),
                opt(
                    "auto",
                    "Auto",
                    "Writes in the folder, asks for anything outside it",
                    ModeKind::Auto,
                ),
                opt(
                    "full-access",
                    "Full access",
                    "No sandbox, never asks",
                    ModeKind::Full,
                ),
            ],
            "full-access",
        ),
        Transport::PiRpc => return None,
        Transport::Acp => return advertised_for(provider),
    };
    Some(ProviderModes {
        provider: provider.into(),
        modes,
        default: default.into(),
    })
}

/// Sets the run's permission mode from the person's pick `mode` for the spec's provider: the CLI's default (full auto)
/// or a mode it does not offer leaves the run as it is; any other is the CLI's own id on
/// [`SessionSpec::permission_mode`], which each driver passes through its own flag or call. An ACP agent whose modes
/// this process has not learned yet gets the pick as is: its session sets it or refuses to start. A friend's run keeps
/// its own asking mode.
pub fn apply(spec: &mut SessionSpec, mode: &str) {
    if spec.asks {
        return;
    }
    let Some(modes) = provider_modes(&spec.account.provider) else {
        if transport_for(&spec.account.provider) == Transport::Acp {
            spec.permission_mode = Some(mode.to_string());
        }
        return;
    };
    if mode != modes.default && modes.has(mode) {
        spec.permission_mode = Some(mode.to_string());
    }
}

/// What an ACP agent's answer advertised for `provider` in this process, if anything (never Claude Code's or Codex's
/// fixed lists): what a cache keeps for it.
pub fn advertised_for(provider: &str) -> Option<ProviderModes> {
    advertised().lock().ok()?.get(provider).cloned()
}

/// Keep `modes` as what [`provider_modes`] offers for its ACP agent (a cached list read back, say).
pub fn remember(modes: ProviderModes) {
    if modes.modes.is_empty() {
        return;
    }
    if let Ok(mut a) = advertised().lock() {
        a.insert(modes.provider.clone(), modes);
    }
}

/// The modes an ACP `session/new` (or `session/load`) answer lists (`modes { currentModeId, availableModes }`),
/// remembered for `provider`; `None` when it lists none.
pub fn note_session_answer(provider: &str, answer: &serde_json::Value) -> Option<ProviderModes> {
    let m = &answer["modes"];
    let listed: Vec<(String, String, Option<String>)> = m["availableModes"]
        .as_array()?
        .iter()
        .filter_map(|x| {
            let id = x["id"].as_str()?.to_string();
            let name = x["name"].as_str().unwrap_or(&id).to_string();
            Some((id, name, x["description"].as_str().map(String::from)))
        })
        .collect();
    let current = m["currentModeId"].as_str()?;
    remember_advertised(provider, &listed, current);
    advertised_for(provider)
}

/// Learn an ACP agent's modes before its first run on this computer, the way it gives them: `initialize`, then one
/// `session/new` and nothing else (no prompt), and the agent is stopped. They are remembered for `provider`; `None`
/// when its answer lists none or the session was refused (a sign-in first).
pub async fn probe_acp(
    provider: &str,
    program: &std::path::Path,
    args: &[String],
    account: &crate::AccountEnv,
    cwd: &std::path::Path,
) -> crate::Result<Option<ProviderModes>> {
    let (_, session) = crate::models::acp_probe(program, args, account, cwd).await?;
    Ok(session
        .ok()
        .and_then(|answer| note_session_answer(provider, &answer)))
}

fn advertised() -> &'static Mutex<HashMap<String, ProviderModes>> {
    static A: OnceLock<Mutex<HashMap<String, ProviderModes>>> = OnceLock::new();
    A.get_or_init(Default::default)
}

/// An ACP agent's session answer listed `modes` (id, name, description) with `current` as the one it starts in:
/// they are what [`provider_modes`] offers for `provider` from now on, with `current` the default.
pub fn remember_advertised(
    provider: &str,
    modes: &[(String, String, Option<String>)],
    current: &str,
) {
    if modes.is_empty() {
        return;
    }
    let list = ProviderModes {
        provider: provider.into(),
        modes: modes
            .iter()
            .map(|(id, name, detail)| {
                opt(id, name, detail.as_deref().unwrap_or(""), ModeKind::Other)
            })
            .collect(),
        default: current.into(),
    };
    remember(list);
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{claude, codex, refusal_for, AccountEnv};

    fn spec(provider: &str) -> SessionSpec {
        let mut s = SessionSpec::new(provider, AccountEnv::default());
        s.account.provider = provider.into();
        s.cwd = std::env::temp_dir();
        s
    }

    fn ids(p: &ProviderModes) -> Vec<&str> {
        p.modes.iter().map(|m| m.id.as_str()).collect()
    }

    /// Claude Code's modes in its own ids and cycle order, Codex's three presets, none for Pi; full auto is each
    /// default.
    #[test]
    fn each_cli_lists_its_own_modes_with_full_auto_the_default() {
        let c = provider_modes("claude").unwrap();
        assert_eq!(
            ids(&c),
            [
                "default",
                "acceptEdits",
                "plan",
                "auto",
                "bypassPermissions"
            ]
        );
        assert_eq!(c.default, "bypassPermissions");
        let x = provider_modes("codex").unwrap();
        assert_eq!(ids(&x), ["read-only", "auto", "full-access"]);
        assert_eq!(x.default, "full-access");
        assert_eq!(provider_modes("pi"), None);
    }

    /// Shift+Tab moves to the next mode and wraps; from a mode the CLI does not offer it moves from the default.
    #[test]
    fn next_cycles_in_the_clis_order_and_wraps() {
        let c = provider_modes("claude").unwrap();
        assert_eq!(c.next("default"), "acceptEdits");
        assert_eq!(c.next("plan"), "auto");
        assert_eq!(c.next("bypassPermissions"), "default");
        assert_eq!(c.next("nonsense"), "default");
        let mut seen = vec![c.default.clone()];
        for _ in 0..c.modes.len() {
            let n = c.next(seen.last().unwrap()).to_string();
            seen.push(n);
        }
        assert_eq!(
            seen.first(),
            seen.last(),
            "a full cycle comes back: {seen:?}"
        );
    }

    /// Every Claude mode reaches `--permission-mode` as itself; the default leaves the run full auto.
    #[test]
    fn a_claude_pick_reaches_its_permission_mode_flag() {
        let flag = |s: &SessionSpec| {
            let a = claude::transport_args_for(s, None, false, None);
            a[a.iter().position(|x| x == "--permission-mode").unwrap() + 1].clone()
        };
        for m in provider_modes("claude").unwrap().modes {
            let mut s = spec("claude");
            apply(&mut s, &m.id);
            assert_eq!(flag(&s), m.id, "{m:?}");
            assert_eq!(refusal_for(&s), None, "{m:?} starts anywhere");
        }
        let mut s = spec("claude");
        apply(&mut s, "bypassPermissions");
        assert_eq!(
            s.permission_mode, None,
            "the default adds nothing to the run"
        );
        apply(&mut s, "yolo");
        assert_eq!(
            s.permission_mode, None,
            "a mode Claude does not offer is not passed on"
        );
        let mut friend = spec("claude");
        friend.asks = true;
        apply(&mut friend, "acceptEdits");
        assert_eq!(
            friend.permission_mode, None,
            "a friend's run keeps its own asking mode"
        );
        assert_eq!(flag(&friend), "default");
    }

    /// Codex's presets reach `thread/start` as its own approval policy and sandbox.
    #[test]
    fn a_codex_pick_reaches_its_approval_policy_and_sandbox() {
        for (mode, want) in [
            ("read-only", ("on-request", "read-only")),
            ("auto", ("on-request", "workspace-write")),
            ("full-access", ("never", "danger-full-access")),
        ] {
            let mut s = spec("codex");
            apply(&mut s, mode);
            assert_eq!(refusal_for(&s), None, "{mode}");
            let p = codex::thread_start_params(&s);
            assert_eq!(
                (
                    p["approvalPolicy"].as_str().unwrap(),
                    p["sandbox"].as_str().unwrap()
                ),
                want,
                "{mode}"
            );
        }
        // A run that only reads stays in the read-only sandbox whatever the pick.
        let mut s = spec("codex");
        s.codes_elsewhere = true;
        apply(&mut s, "auto");
        assert_eq!(codex::policy_for(&s), ("on-request", "read-only"));
    }

    /// An ACP agent offers the modes its session advertised, the one it started in as the default, and a pick of
    /// one passes to the run as the agent's own id.
    #[test]
    fn an_acp_agent_offers_what_it_advertised() {
        let p = "fake-acp-modes-test";
        assert_eq!(provider_modes(p), None, "nothing before it has started");
        let mut early = spec(p);
        apply(&mut early, "architect");
        assert_eq!(
            early.permission_mode.as_deref(),
            Some("architect"),
            "before its modes are known the pick goes to the agent, which sets it or refuses"
        );
        let listed = [("ask", "Ask"), ("code", "Code"), ("architect", "Architect")]
            .map(|(i, n)| (i.to_string(), n.to_string(), None));
        remember_advertised(p, &listed, "code");
        let m = provider_modes(p).unwrap();
        assert_eq!(
            (ids(&m), m.default.as_str()),
            (vec!["ask", "code", "architect"], "code")
        );
        assert_eq!(m.next("architect"), "ask");
        let mut s = spec(p);
        apply(&mut s, "architect");
        assert_eq!(s.permission_mode.as_deref(), Some("architect"));
        assert_eq!(refusal_for(&s), None, "the agent enforces its own mode");
        let mut d = spec(p);
        apply(&mut d, "code");
        assert_eq!(d.permission_mode, None);
    }
}
