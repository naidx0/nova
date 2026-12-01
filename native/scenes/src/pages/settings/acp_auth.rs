//! Sign-in for ACP agents. An agent that handles its own sign-in (`AuthMethodInfo::via_acp`: Devin's `devin-browser`)
//! is signed in by its own browser flow, `seq_providers::acp::authenticate`, which waits for the person (up to five
//! minutes). It runs only from the person's click on the row's Sign in pill, never on its own; listing the methods
//! (ACP `initialize`) starts the agent but signs nothing in. A method with `via_acp` false keeps the terminal-pane flow.

use gpui::{App, AppContext, Entity, Global};
use seq_providers::acp::AuthMethodInfo;

use super::clis::Cli;

/// Where one agent's sign-in stands: waiting for the browser, or what stopped it (a plain sentence).
#[derive(Clone, Debug, PartialEq)]
pub enum Run {
    Waiting,
    Failed(String),
}

#[derive(Default)]
pub struct AcpAuth {
    /// Each ACP agent's listed methods, by agent kind.
    pub methods: Vec<(String, Vec<AuthMethodInfo>)>,
    pub runs: Vec<(String, Run)>,
    /// Each ACP agent's `initialize` handshake: the agent's name, or why it did not answer. An agent is ready only
    /// once it answered; being found on PATH is not enough.
    pub handshakes: Vec<(String, Result<String, String>)>,
}

struct Global_(Entity<AcpAuth>);

impl Global for Global_ {}

fn state(cx: &mut App) -> Entity<AcpAuth> {
    if let Some(g) = cx.try_global::<Global_>() {
        return g.0.clone();
    }
    let e = cx.new(|_| AcpAuth::default());
    cx.set_global(Global_(e.clone()));
    e
}

/// The agent's methods the app signs in itself, the first of them with the label its pill carries: "Sign in", or
/// "Sign in with <name>" where the agent lists several.
pub fn sign_in_pill(methods: &[AuthMethodInfo]) -> Option<(String, String)> {
    let mine: Vec<&AuthMethodInfo> = methods.iter().filter(|m| m.via_acp).collect();
    let first = mine.first()?;
    let named = ["log in", "sign in"].iter().any(|w| first.name.to_ascii_lowercase().starts_with(w));
    let label = match () {
        _ if mine.len() == 1 => "Sign in".to_string(),
        // Antigravity names its method "Log in with Google": the name is the label, never "Sign in with Log in ...".
        _ if named => first.name.clone(),
        _ => format!("Sign in with {}", first.name),
    };
    Some((first.id.clone(), label))
}

/// Whether `cli`'s row offers its sign-in: signed out by its status, or, with no status to read, when its last real start
/// or model listing said "auth required" (seq_providers::acp::auth_required; an Antigravity that is signed in is never
/// asked again). The sample, with no back end, keeps the pill.
pub fn needs_sign_in(cli: &Cli, cx: &App) -> bool {
    match cli.sign_in {
        super::clis::SignIn::SignedIn => false,
        super::clis::SignIn::SignedOut => true,
        super::clis::SignIn::Unknown => match nova_data::api(cx) {
            None => true,
            Some(api) => spec_for(&api, cli).is_some_and(|s| seq_providers::acp::auth_required(&s.program, &s.account.account_id)),
        },
    }
}

/// The pill for `kind`: its method id and label.
pub fn pill_for(kind: &str, cx: &mut App) -> Option<(String, String)> {
    let e = state(cx);
    let a = e.read(cx);
    a.methods.iter().find(|(k, _)| k == kind).and_then(|(_, m)| sign_in_pill(m))
}

pub fn run_of(kind: &str, cx: &mut App) -> Option<Run> {
    let e = state(cx);
    e.read(cx).runs.iter().find(|(k, _)| k == kind).map(|(_, r)| r.clone())
}

pub fn set_run(kind: &str, run: Option<Run>, cx: &mut App) {
    state(cx).update(cx, |a, _| {
        a.runs.retain(|(k, _)| k != kind);
        a.runs.extend(run.map(|r| (kind.to_string(), r)));
    });
    cx.refresh_windows();
}

/// What the pages list in place of the agents' answers (scenes and tests).
pub fn set_methods(cx: &mut App, methods: Vec<(String, Vec<AuthMethodInfo>)>) {
    state(cx).update(cx, |a, _| a.methods = methods);
}

fn spec_for(api: &nova_data::Api, cli: &Cli) -> Option<seq_providers::SessionSpec> {
    let live = api.live.get().cloned()?;
    let mut spec = seq_providers::SessionSpec::new(cli.path.clone()?, live.account_for(0, &cli.kind));
    spec.cwd = std::env::temp_dir();
    spec.args = seq_providers::acp_args(&cli.kind).unwrap_or_default().to_vec();
    Some(spec)
}

/// Each ACP agent's handshake as the last check got it; `None` while it has not answered.
pub fn handshake(kind: &str, cx: &mut App) -> Option<Result<String, String>> {
    let e = state(cx);
    e.read(cx).handshakes.iter().find(|(k, _)| k == kind).map(|(_, h)| h.clone())
}

/// What the pages show in place of the agents' handshakes (scenes and tests).
pub fn set_handshakes(cx: &mut App, handshakes: Vec<(String, Result<String, String>)>) {
    state(cx).update(cx, |a, _| a.handshakes = handshakes);
}

/// Runs each installed ACP agent's `initialize` handshake (nothing signed in), once per check: its sign-in methods and
/// whether it answers at all.
pub fn load(list: &[Cli], cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    if nova_data::testing::fake_installer().is_some() {
        return;
    }
    let e = state(cx);
    for c in list.iter().filter(|c| c.installed() && seq_providers::acp_args(&c.kind).is_some()) {
        let (Some(spec), kind) = (spec_for(&api, c), c.kind.clone()) else { continue };
        let task = cx.background_executor().spawn(async move {
            let (program, args, account, cwd) = (spec.program.clone(), spec.args.clone(), spec.account.clone(), spec.cwd.clone());
            nova_data::seq_shell::rt::block_on(seq_providers::models::acp_handshake(&program, &args, &account, &cwd)).map_err(|e| e.to_string())
        });
        let e = e.clone();
        cx.spawn(async move |cx| {
            let found = task.await;
            cx.update(|cx| {
                e.update(cx, |a, _| {
                    a.handshakes.retain(|(k, _)| *k != kind);
                    a.handshakes.push((kind.clone(), found.as_ref().map(|h| h.agent.clone().unwrap_or_else(|| kind.clone())).map_err(Clone::clone)));
                    if let Ok(h) = found {
                        a.methods.retain(|(k, _)| *k != kind);
                        a.methods.push((kind, h.auth_methods));
                    }
                });
                cx.refresh_windows();
            });
        })
        .detach();
    }
}

/// The person's click on Sign in: the agent runs the method in its own browser; the row waits, then the check runs
/// again. A failure keeps the error's own words.
pub fn sign_in(cli: Cli, method_id: String, cx: &mut App) {
    let Some(api) = nova_data::api(cx) else { return };
    if run_of(&cli.kind, cx) == Some(Run::Waiting) {
        return;
    }
    let Some(spec) = spec_for(&api, &cli) else { return };
    let kind = cli.kind.clone();
    set_run(&kind, Some(Run::Waiting), cx);
    let task = cx.background_executor().spawn(async move { nova_data::seq_shell::rt::block_on(seq_providers::acp::authenticate(spec, &method_id)).map_err(|e| e.to_string()) });
    cx.spawn(async move |cx| {
        let done = task.await;
        cx.update(|cx| {
            set_run(&kind, done.err().map(Run::Failed), cx);
            super::clis::refresh_one(&kind, cx);
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;
    use seq_providers::LoginFlow;

    fn method(id: &str, name: &str, via_acp: bool) -> AuthMethodInfo {
        AuthMethodInfo { id: id.into(), name: name.into(), description: None, flow: LoginFlow::Pty { argv: vec![], env: Default::default() }, via_acp }
    }

    #[test]
    fn only_a_method_the_agent_signs_in_itself_gets_the_pill() {
        let one = [method("devin-browser", "Browser", true)];
        assert_eq!(sign_in_pill(&one), Some(("devin-browser".into(), "Sign in".into())));
        let two = [method("terminal", "Terminal", false), method("a", "Browser", true), method("b", "Key", true)];
        assert_eq!(sign_in_pill(&two), Some(("a".into(), "Sign in with Browser".into())));
        assert_eq!(sign_in_pill(&[method("terminal", "Terminal", false)]), None, "a terminal flow keeps the terminal pane");
        assert_eq!(sign_in_pill(&[]), None);
        let agy = [method("oauth-personal", "Log in with Google", true), method("oauth-business", "Log in with Google Workspace", true)];
        assert_eq!(sign_in_pill(&agy), Some(("oauth-personal".into(), "Log in with Google".into())), "a method named as an action is its own label");
    }

    /// An ACP agent with no status command (Antigravity) is not asked to sign in while its last start did not say
    /// "auth required": the pill showed for every agent not known to be signed in. Signed out still offers it.
    #[gpui::test]
    fn the_pill_waits_for_an_auth_required_answer(cx: &mut gpui::TestAppContext) {
        use super::super::clis::SignIn;
        cx.executor().allow_parking();
        let booted = nova_data::testing::boot_temp("acp-auth-needs");
        cx.update(|cx| nova_data::install(booted, cx));
        let agy = Cli {
            kind: "antigravity".into(),
            name: "Antigravity".into(),
            path: Some(std::path::PathBuf::from("/usr/local/bin/agy")),
            version: Some("1.0.0".into()),
            sign_in: SignIn::Unknown,
            account: None,
            env: Vec::new(),
            cwd: None,
            install: None,
        };
        assert!(!cx.update(|cx| needs_sign_in(&agy, cx)), "no auth-required answer: no pill");
        let out = Cli { sign_in: SignIn::SignedOut, ..agy.clone() };
        assert!(cx.update(|cx| needs_sign_in(&out, cx)), "signed out by its status: the pill");
        let signed = Cli { sign_in: SignIn::SignedIn, ..agy };
        assert!(!cx.update(|cx| needs_sign_in(&signed, cx)));
    }
}
