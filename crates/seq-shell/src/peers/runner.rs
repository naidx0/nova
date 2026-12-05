//! How a peer prompt runs on this machine: the agent of the chat that was mentioned, in this machine's folder for
//! the chat, with the settings of the person whose machine runs it, never the sender's. Mode,
//! model and effort come from the chat's settings for that agent; a model left to the app is this computer's Settings
//! default for that agent, else the agent's own. The usage is this machine's, so it bills this person's plan
//! (`billing_owner`: compute never moves).
use super::machine::RunRequest;
use sequence_core::approval::Mode;
use sequence_core::groupchat::{default_model, MemberModel, ModelAsk, Pinned};
use std::path::PathBuf;

#[derive(Debug, Clone, PartialEq)]
pub struct RunPlan {
    /// The provider to start (`claude`, `codex`, ...).
    pub provider: String,
    pub mode: Mode,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub folder: PathBuf,
    /// What the agent is given: the shared-project rule (`workspace::sync_rule_file`), then the peer's words framed
    /// as a peer's (or the person's own words).
    pub prompt: String,
    /// Who pays: always this machine's person.
    pub billed_to: String,
    /// The Pilot whose turn this is (`Turn::teammate`): its persona, model, tools and ceiling, under the peer seat.
    pub teammate: Option<String>,
}

/// The words inside a peer frame (`<peer-message ...>` ... `</peer-message>`); the agent still gets the whole frame.
pub fn inner_text(text: &str) -> &str {
    let Some(rest) = text.strip_prefix("<peer-message") else {
        return text;
    };
    let Some(start) = rest.find(">\n") else {
        return text;
    };
    let body = &rest[start + 2..];
    match body.rfind("\n</peer-message>") {
        Some(end) => &body[..end],
        None => text,
    }
}

/// The run for a request, or why it cannot run here (fail closed: no folder, no agent). `settings`: this computer's
/// Settings default model, for a run no one picked a model for.
pub fn plan(req: &RunRequest, settings: Option<(String, MemberModel)>) -> Result<RunPlan, String> {
    let folder = req
        .project
        .clone()
        .filter(|p| p.is_dir())
        .ok_or("this chat has no project folder on this machine")?;
    if req.provider.is_empty() {
        return Err("the mentioned agent is not one this machine runs".into());
    }
    let s = &req.prompt.settings;
    let (model, effort) = match &s.model {
        Some(m) => (Some(m.clone()), s.effort.clone()),
        // A Pilot's run takes the Pilot's own order when it starts (`teammates::direct_turn_in`).
        None if req.pilot.is_some() => (None, s.effort.clone()),
        None => {
            let ask = ModelAsk {
                agent: Some(&req.provider),
                pinned: Pinned::None,
                pilot: None,
                settings,
                kept: None,
                added: &[],
                shown: false,
            };
            match default_model(&ask, sequence_core::providers::registry()) {
                Some((_, m)) => (Some(m.model), s.effort.clone().or(m.effort)),
                None => (None, s.effort.clone()),
            }
        }
    };
    Ok(RunPlan {
        provider: req.provider.clone(),
        mode: s.mode,
        model,
        effort,
        folder,
        prompt: format!(
            "{}
{}",
            seq_peer::workspace::sync_rule_file(&req.fetch),
            req.prompt.text
        ),
        billed_to: req.prompt.billed_to.clone(),
        teammate: req.pilot.clone(),
    })
}

/// The model another of the person's computers sent, by the id this computer's provider knows it by (an alias or a
/// retired id an older computer sends is normalized), or why it cannot run here (`here` names this computer): this
/// computer runs no such provider, or its provider cannot name the model. Never swapped for another model.
pub fn sent_model(here: &str, provider: &str, model: &str) -> Result<String, String> {
    let Some(p) = sequence_core::providers::registry().provider(provider) else {
        return Err(format!("{here} does not run {provider}."));
    };
    (p.resolve_known_model(model))
        .ok_or_else(|| format!("{here}'s {} does not list {model}.", p.name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_words_inside_a_peer_frame_choose_the_model_and_the_frame_is_kept() {
        let id = seq_peer::id::Identity::from_seed(&[1; 32]).key();
        let framed = seq_peer::prompt::frame_peer_text(
            "Editor",
            "Bo",
            "bo",
            &id,
            "m1",
            "Alex",
            "fix the typo",
        );
        assert_eq!(inner_text(&framed), "fix the typo");
        assert_eq!(inner_text("plain words"), "plain words");
        assert_eq!(inner_text("<peer-message broken"), "<peer-message broken");
    }

    fn request(project: Option<PathBuf>, settings: seq_peer::RunSettings) -> RunRequest {
        let id = seq_peer::id::Identity::from_seed(&[2; 32]).key();
        RunRequest {
            chat_id: "c1".into(),
            run: "r1".into(),
            provider: "claude".into(),
            pilot: None,
            prompt: seq_peer::PeerPrompt {
                chat_id: "c1".into(),
                message_id: "m1".into(),
                agent: "claude".into(),
                from: "bo".into(),
                from_name: "Bo".into(),
                from_key: id,
                billed_to: "alex".into(),
                text: seq_peer::prompt::frame_peer_text(
                    "Editor",
                    "Bo",
                    "bo",
                    &id,
                    "m1",
                    "Alex",
                    "fix the typo",
                ),
                hops: 0,
                own: false,
                chain: vec!["bo".into()],
                origin_unknown: false,
                root_run: String::new(),
                settings,
            },
            project,
            place: Default::default(),
            fetch: seq_peer::workspace::FetchConfig::default(),
            hosted: true,
        }
    }

    #[test]
    fn a_shared_pilots_request_plans_that_pilots_turn_and_any_other_agent_plans_none() {
        let dir = std::env::temp_dir();
        let mut req = request(Some(dir), seq_peer::RunSettings::default());
        assert_eq!(plan(&req, None).unwrap().teammate, None);
        req.pilot = Some("juniper".into());
        assert_eq!(
            plan(&req, None).unwrap().teammate.as_deref(),
            Some("juniper")
        );
    }

    #[test]
    fn a_run_uses_the_runners_settings_its_folder_and_starts_with_the_shared_project_rule() {
        let dir = std::env::temp_dir();
        let set = seq_peer::RunSettings {
            mode: Mode::Auto,
            model: Some("claude-sonnet-4-6".into()),
            effort: Some("high".into()),
        };
        let p = plan(&request(Some(dir.clone()), set), None).unwrap();
        assert_eq!(
            (p.model.as_deref(), p.effort.as_deref(), p.mode),
            (Some("claude-sonnet-4-6"), Some("high"), Mode::Auto)
        );
        assert_eq!(p.folder, dir);
        assert_eq!(p.billed_to, "alex");
        assert!(p.prompt.starts_with("# Shared project"), "{}", p.prompt);
        assert!(
            p.prompt.ends_with("on this computer."),
            "the peer's frame follows the rule"
        );
        // Fail closed: no folder here, no run (never the app's own folder).
        let none = plan(&request(None, seq_peer::RunSettings::default()), None);
        assert!(none.is_err());
        let gone = plan(
            &request(
                Some(dir.join("no-such-folder-here")),
                seq_peer::RunSettings::default(),
            ),
            None,
        );
        assert!(gone.is_err());
        // Contract change (one default-model order): a model left to the app is no longer the router table's pick
        // for the prompt; with no Settings default for this agent it is none, and the agent's CLI runs its own.
        let auto = plan(&request(Some(dir), seq_peer::RunSettings::default()), None).unwrap();
        assert_eq!(
            auto.mode,
            Mode::Ask,
            "the strict default until the owner sets one"
        );
        assert_eq!(auto.model, None);
    }

    /// A run no one picked a model for (an older computer's ask, a friend's prompt) runs this computer's Settings
    /// default when its provider is this agent's, never the router's pick for the words. A Pilot's run takes the
    /// Pilot's own order when it starts, so nothing is set for it here.
    #[test]
    fn a_run_with_no_model_takes_this_computers_settings_default() {
        let dir = std::env::temp_dir();
        let settings = |p: &str, m: &str| {
            let m = sequence_core::groupchat::MemberModel {
                model: m.into(),
                effort: None,
            };
            Some((p.to_string(), m))
        };
        let req = request(Some(dir), seq_peer::RunSettings::default());
        let ran = |req: &RunRequest, s| plan(req, s).unwrap().model;
        assert_eq!(
            ran(&req, settings("claude", "sonnet")).as_deref(),
            Some("sonnet")
        );
        assert_eq!(
            ran(&req, settings("codex", "gpt-6-sol")),
            None,
            "another provider's default"
        );
        assert_eq!(
            ran(&req, settings("claude", "claude-not-listed-1")),
            None,
            "a model it does not list"
        );
        let mut pilot = req.clone();
        pilot.pilot = Some("juniper".into());
        assert_eq!(
            ran(&pilot, settings("claude", "sonnet")),
            None,
            "a Pilot's own order"
        );
    }

    /// A model another of the person's computers sent runs as sent, by the id this computer's provider knows it by: an
    /// alias or a retired id an older computer still sends ("claude-sonnet-4-6", "Haiku 4.5") is normalized, not refused.
    /// One the provider cannot name is refused in one sentence naming this computer, the provider and the model; never
    /// swapped for another model.
    #[test]
    fn a_sent_model_runs_by_the_id_known_here_or_is_refused_naming_this_computer() {
        let sent = |p: &str, m: &str| sent_model("Studio", p, m);
        assert_eq!(sent("claude", "sonnet"), Ok("sonnet".to_string()));
        assert_eq!(
            sent("claude", "claude-sonnet-4-6"),
            Ok("claude-sonnet-4-6".to_string()),
            "a retired id"
        );
        assert_eq!(
            sent("claude", "Haiku 4.5"),
            Ok("claude-haiku-4-5".to_string()),
            "a name"
        );
        assert_eq!(
            sent("claude", "gpt-6-sol"),
            Err("Studio's Claude Code does not list gpt-6-sol.".to_string())
        );
        assert_eq!(
            sent("gemini-x", "pro"),
            Err("Studio does not run gemini-x.".to_string())
        );
    }
}
