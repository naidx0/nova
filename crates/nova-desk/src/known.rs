//! The agents that Nova can bring to a computer, and what their vendors say one types for it.

use std::sync::OnceLock;

use nova_model::AgentInfo;

/// A program that Nova can bring here, with the words of its vendor: beside each stands where they are.
///
/// An installer that asks something at its end waits for ever where nobody sees it, and takes the sign-in that Nova types next
/// for the answer. So each is told what it would ask: that of Codex by its own word, that of Copilot by the way to its folder.
/// Where neither helps its terminal is seen (`Asks`).
#[derive(Debug)]
pub struct Known {
    pub agent: &'static str,
    pub label: &'static str,
    /// What one pays for, as one calls it. Empty: it takes the plans of others (`USES`).
    pub plan: &'static str,
    windows: &'static str,
    unix: &'static str,
    signs_in: &'static str,
    asks: Asks,
}

/// When it asks something in its terminal, so that one has to see that.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Asks {
    /// All that a person does is in the browser.
    Nothing,
    /// Its installer begins the sign-in itself at its end, and asks more than that.
    Always,
}

/// The first minute offers these in order, up to Copilot which waits to be added.
pub const KNOWN: [Known; 8] = [
    // https://code.claude.com/docs/en/setup and https://code.claude.com/docs/en/cli-reference.
    Known {
        agent: "claude",
        label: "Claude Code",
        plan: "Claude",
        windows: r#"powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://claude.ai/install.ps1 | iex""#,
        unix: "curl -fsSL https://claude.ai/install.sh | bash",
        signs_in: "claude auth login",
        asks: Asks::Nothing,
    },
    // https://developers.openai.com/codex/cli/reference.
    Known {
        agent: "codex",
        label: "Codex",
        plan: "ChatGPT",
        windows: r#"powershell -NoProfile -ExecutionPolicy Bypass -Command "Set-Item env:CODEX_NON_INTERACTIVE 1; irm https://chatgpt.com/codex/install.ps1 | iex""#,
        unix: "curl -fsSL https://chatgpt.com/codex/install.sh | CODEX_NON_INTERACTIVE=1 sh",
        signs_in: "codex login",
        asks: Asks::Nothing,
    },
    // https://antigravity.google/docs/cli/install and https://antigravity.google/docs/install.
    Known {
        agent: "antigravity",
        label: "Antigravity",
        plan: "Google AI",
        windows: r#"powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://antigravity.google/cli/install.ps1 | iex""#,
        unix: "curl -fsSL https://antigravity.google/cli/install.sh | bash",
        signs_in: "agy login",
        asks: Asks::Nothing,
    },
    // https://docs.grok.com/build/overview and https://docs.grok.com/build/cli/reference.
    Known {
        agent: "grok",
        label: "Grok Build",
        plan: "SuperGrok",
        windows: r#"powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://x.ai/cli/unified/install.ps1 | iex""#,
        unix: "curl -fsSL https://x.ai/cli/unified/install.sh | bash",
        signs_in: "grok login",
        asks: Asks::Nothing,
    },
    // https://docs.devin.ai/cli and https://docs.devin.ai/cli/reference/commands.
    Known {
        agent: "devin",
        label: "Devin",
        plan: "Devin",
        windows: r#"powershell -NoProfile -ExecutionPolicy Bypass -Command "irm https://static.devin.ai/cli/setup.ps1 | iex""#,
        unix: "curl -fsSL https://cli.devin.ai/install.sh | bash",
        signs_in: "devin auth login",
        asks: Asks::Always,
    },
    // https://omp.sh and https://github.com/can1357/oh-my-pi/blob/main/docs/providers.md.
    Known {
        agent: "omp",
        label: "OMP",
        plan: "",
        // Its installer leaves the bar of PowerShell on, and the download would wait for that.
        windows: r#"powershell -NoProfile -ExecutionPolicy Bypass -Command "Set-Variable ProgressPreference SilentlyContinue; irm https://omp.sh/install.ps1 | iex""#,
        unix: "curl -fsSL https://omp.sh/install | sh",
        signs_in: "omp login",
        asks: Asks::Nothing,
    },
    // https://github.com/anomalyco/opencode/tree/v2.7.0 and https://opencode.ai/docs/cli/acp
    Known {
        agent: "opencode",
        label: "OpenCode",
        plan: "Free models",
        windows: "npm.cmd install -g @opencode/cli@latest",
        unix: "npm install -g @opencode/cli@latest",
        signs_in: "opencode auth login",
        asks: Asks::ToSignIn,
    },
    // https://docs.github.com/en/copilot/reference/copilot-cli-reference/cli-command-reference.
    Known {
        agent: "copilot",
        label: "GitHub Copilot",
        plan: "Copilot",
        windows: "winget install --id GitHub.Copilot --source winget",
        unix: r#"curl -fsSL https://gh.io/copilot-install | PATH="$HOME/.local/bin:$PATH" bash"#,
        signs_in: "copilot login",
        asks: Asks::Nothing,
    },
];

/// The answers to the first question.
pub fn first_six() -> impl Iterator<Item = &'static Known> {
    KNOWN.iter().take_while(|it| it.agent != "copilot")
}

/// What one pays for, where the name of the agent does not say it already.
pub fn pays(agent: &str) -> &'static str {
    known(agent).filter(|it| !it.label.contains(it.plan)).map_or("", |it| it.plan)
}

/// The same under the name of the agent on its card, where each of them has a line. The plan of Devin has that name itself,
/// so its maker stands there.
pub fn under(agent: &str) -> &'static str {
    known(agent).map_or("", |it| if it.plan == it.label { "Cognition" } else { it.plan })
}

<<<<<<< the-base
/// How much its installer loads, where that is so much that one waits for it.
pub fn loads(agent: &str) -> &'static str {
    if agent == "omp" { "About 400 MB" } else { "" }
}

/// It takes the plans of others, so one says which.
pub fn takes_others(agent: &str) -> bool {
||||||| 8ce786ddd7
/// It has no sign-in of its own, and works with a key.
pub fn wants_key(agent: &str) -> bool {
=======
/// Which provider offers models before sign-in. A configured provider can also have paid models.
pub fn free_models(agent: &str) -> Option<&'static str> {
    (agent == "opencode").then_some("opencode/")
}

/// It has no sign-in of its own, and works with a key.
pub fn wants_key(agent: &str) -> bool {
>>>>>>> as-it-was
    known(agent).is_some_and(|it| it.plan.is_empty())
}

/// What OMP can use.
#[derive(Debug, PartialEq)]
pub struct Use {
    /// As its own `omp login` takes it, and as its models begin.
    pub id: &'static str,
    /// What one needs for it, or what stands against it.
    pub pays: &'static str,
    /// It asks something in the terminal, or shows a code there.
    asks: bool,
    /// What its maker writes about that. The terminal is folded away, and OMP says none of it.
    pub says: &'static str,
}

/// What most people have comes first, and last what costs nothing. All others are in OMP's own list (`ELSE`).
pub const USES: [Use; 6] = [
    Use { id: "openai-codex", pays: "Your plan", asks: false, says: "" },
    // https://code.claude.com/docs/en/legal-and-compliance.
    Use {
        id: "anthropic",
        pays: "Not permitted by Anthropic",
        asks: false,
        says: "Anthropic does not permit its plans in other programs",
    },
    Use { id: "xai-oauth", pays: "Your plan", asks: true, says: "" },
    Use { id: "github-copilot", pays: "Your plan", asks: true, says: "" },
    Use { id: "openrouter", pays: "Pay by use", asks: false, says: "" },
    // https://stencil.so/legal/terms, 3.5.
    Use {
        id: "stencil",
        pays: "One free model",
        asks: false,
        says: "Stencil may train on what you send, until you turn that off in your account",
    },
];

/// OMP asks in its terminal what it should be.
pub const ELSE: Use = Use { id: "", pays: "", asks: true, says: "" };

impl Use {
    pub fn name(&self) -> String {
        if self.id.is_empty() { "OMP".into() } else { nova_model::service(self.id) }
    }

    pub fn asks(&self) -> bool {
        self.asks
    }

    /// `asks`: the command of OMP that would ask which one.
    pub fn signs_in(&self, asks: &str) -> String {
        format!("{asks} {}", self.id).trim_end().into()
    }
}

/// Whose models it has now, by their ids and as one calls them. First comes the one that it begins with.
pub fn used(agent: &AgentInfo) -> Vec<(&str, String)> {
    if takes_others(&agent.name) { nova_model::services(&agent.models) } else { vec![] }
}

/// Whether somebody signed in to this one there. A key that it found does not go away with a sign-out, nor come with a sign-in.
pub fn has_signed_in(agent: &AgentInfo, id: &str) -> bool {
    used(agent).iter().any(|it| it.0 == id && !it.1.ends_with(nova_model::BY_KEY))
}

/// The command that signs it out of one of them. `omp logout` would begin a talk.
pub fn signs_out_of(agent: &AgentInfo, id: &str) -> Option<String> {
    let own = signs_in(agent);
    let program = own.strip_suffix("login").filter(|_| takes_others(&agent.name))?;
    Some(format!("{program}auth-broker logout {id}"))
}

/// Whether what this command does to one of them has come about. Nothing: it is about none of them.
pub fn is_so(agent: &AgentInfo, command: &str) -> Option<bool> {
    let of = |begin: &str| command.strip_prefix(begin).filter(|it| !it.is_empty() && takes_others(&agent.name));
    let there = |id: &str| has_signed_in(agent, id);
    let comes = of(&format!("{} ", signs_in(agent))).map(there);
    comes.or_else(|| of(&signs_out_of(agent, "")?).map(|id| !there(id)))
}

/// Neither has a command that says whether somebody is signed in: only a talk does.
pub fn says_who_in_a_talk(agent: &str) -> bool {
    ["antigravity", "devin"].contains(&agent)
}

/// Its own program says that nobody is signed in, without a talk.
pub fn says_nobody(agent: &str) -> bool {
    ["antigravity", "grok"].contains(&agent)
}

/// Where else its one sign-in counts, by what its maker says: who changes it here changes it there.
pub fn reaches(agent: &str) -> Option<&'static str> {
    (agent == "antigravity").then_some("in the Antigravity app")
}

/// Its installer signs in by itself, so what Nova would type there goes into its questions.
pub fn signs_in_itself(agent: &str) -> bool {
    known(agent).is_some_and(|it| it.asks == Asks::Always)
}

pub fn known(agent: &str) -> Option<&'static Known> {
    KNOWN.iter().find(|k| k.agent == agent)
}

<<<<<<< the-base
/// As people call it, also while no computer has it.
pub fn label(agent: &str) -> Option<&'static str> {
    known(agent).map(|it| it.label).or_else(|| (agent == "opencode").then_some("OpenCode"))
}

/// Where one gets an agent that no installer of its maker brings everywhere: OpenCode has none for Windows.
||||||| 8ce786ddd7
/// Where one gets an agent that no installer of its maker brings everywhere: OpenCode has none for Windows.
=======
/// Where to get the program if its installer cannot run here.
>>>>>>> as-it-was
pub fn page(agent: &str) -> Option<&'static str> {
    match agent {
        "opencode" => Some("https://opencode.ai/docs/"),
        _ => None,
    }
}

/// The command that signs in to it: what its own driver says, else the program itself, which asks for it.
pub fn signs_in(agent: &AgentInfo) -> String {
    let own = Some(&*agent.sign_in).filter(|it| !it.is_empty()).or(known(&agent.name).map(|it| it.signs_in));
    own.unwrap_or(&agent.name).to_owned()
}

/// The command that signs out of it, where its driver says that there is one. None: its maker has none, and one does it
/// within the program.
pub fn signs_out(agent: &AgentInfo) -> Option<String> {
    let there = agent.can.signs_out.then(|| signs_in(agent))?;
    there.rsplit_once("login").map(|(before, after)| format!("{before}logout{after}"))
}

/// Keep the path and quotes of the sign-in when a terminal does not know the program.
pub fn updates(agent: &AgentInfo) -> Option<String> {
    let (program, login) = known(&agent.name)?.signs_in.split_once(' ')?;
    let own = signs_in(agent);
    let verb = if agent.name == "opencode" { "upgrade" } else { "update" };
    Some(format!("{}{verb}", own.strip_suffix(login).map_or_else(|| format!("{program} "), Into::into)))
}

/// The sign-in to GitHub with what it would ask first: which GitHub, how Git talks to it, and that it leaves the keys of the
/// person alone. https://cli.github.com/manual/gh_auth_login.
pub const GITHUB_SIGNS_IN: &str = "gh auth login --hostname github.com --git-protocol https --skip-ssh-key --web";

/// Brings the program of GitHub and signs in to it, in one go: https://github.com/cli/cli#installation. None: nothing on this
/// computer can bring it, and it is on its page.
pub fn github_installs() -> Option<String> {
    if let Some(it) = INSTEAD.get() {
        return Some(it.replace("{agent}", "github")).filter(|it| !it.is_empty());
    }
    if cfg!(windows) {
        // This shell began before there was a way to it.
        let there = GITHUB_SIGNS_IN.replacen("gh", r#"& "$env:ProgramFiles\GitHub CLI\gh.exe""#, 1);
        return Some(format!("winget install --id GitHub.cli --source winget; {there}"));
    }
    let brew =
        ["/opt/homebrew/bin/brew", "/usr/local/bin/brew"].into_iter().find(|it| std::path::Path::new(it).is_file());
    brew.map(|brew| {
        let folder = brew.trim_end_matches("brew");
        format!("{brew} install gh && {folder}{GITHUB_SIGNS_IN}")
    })
}

/// This command is about GitHub.
pub fn is_github(command: &str) -> bool {
    command == GITHUB_SIGNS_IN || github_installs().is_some_and(|it| it == command)
}

/// In a walk nothing is ever installed.
static INSTEAD: OnceLock<String> = OnceLock::new();

/// This runs in the place of every installer. `{agent}` is the one that was asked for.
pub fn pretend(command: &str) {
    _ = INSTEAD.set(command.to_owned());
}

impl Known {
    /// The command that brings it to this computer.
    pub fn installs(&self) -> String {
        INSTEAD.get().map_or_else(|| self.own().to_owned(), |it| it.replace("{agent}", self.agent))
    }

    fn own(&self) -> &'static str {
        if cfg!(windows) { self.windows } else { self.unix }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_way_to_bring_an_agent_here_is_the_vendors_own() {
        for known in &KNOWN {
            for command in [known.windows, known.unix] {
                assert!(!command.contains("http://") && !command.contains("sudo"), "{command}");
            }
            // Its program is not always called what the agent is.
            let program = if known.agent == "antigravity" { "agy" } else { known.agent };
            assert!(known.signs_in.starts_with(program), "the program itself signs in");
        }
    }

    /// OpenCode now appears at first launch too. Its maker calls the update command upgrade.
    #[test]
    fn first_agents_including_opencode_use_their_makers_words() {
        let first: Vec<_> = first_six().map(|it| it.agent).collect();
        assert_eq!(first, ["claude", "codex", "antigravity", "grok", "devin", "omp", "opencode"]);
        for (agent, sign_in, update, sign_out) in [
            ("claude", "claude auth login", "claude update", Some("claude auth logout")),
            ("codex", "codex login", "codex update", Some("codex logout")),
            ("antigravity", "agy login", "agy update", Some("agy logout")),
            ("grok", "grok login", "grok update", Some("grok logout")),
            ("devin", "devin auth login", "devin update", Some("devin auth logout")),
            ("omp", "omp login", "omp update", None),
            ("opencode", "opencode auth login", "opencode upgrade", None),
        ] {
            let mut info = AgentInfo { name: agent.into(), ..AgentInfo::default() };
            info.can.signs_out = sign_out.is_some();
            let all = |it: &AgentInfo| (signs_in(it), updates(it), signs_out(it));
            assert_eq!(all(&info), (sign_in.into(), Some(update.into()), sign_out.map(Into::into)));
            // It was brought a moment ago, so the terminal does not know it by its name.
            info.sign_in = format!("/home/mira/.local/bin/{sign_in}");
            let there = |it: &str| format!("/home/mira/.local/bin/{it}");
            assert_eq!(all(&info), (there(sign_in), Some(there(update)), sign_out.map(there)));
        }
    }

<<<<<<< the-base
    fn model(id: &str, label: &str) -> nova_model::ModelInfo {
        nova_model::ModelInfo { id: id.into(), label: label.into(), efforts: vec![], usual: None, is: None }
    }

    /// With its key in the environment a sign-in that failed was done at once, and one that was over never went away.
    #[test]
    fn who_goes_by_a_key_there_is_not_signed_in() {
        let models = [("openai-codex/gpt", "ChatGPT / GPT"), ("openrouter/twin", "OpenRouter by key / Twin")];
        let models = models.map(|(id, label)| model(id, label)).into();
        let it = AgentInfo { name: "omp".into(), sign_in: "omp login".into(), models, ..AgentInfo::default() };
        assert_eq!(used(&it), [("openai-codex", "ChatGPT".to_owned()), ("openrouter", "OpenRouter by key".into())]);
        for (command, so) in [
            ("login openai-codex", true),
            ("login openrouter", false),
            ("auth-broker logout openai-codex", false),
            ("auth-broker logout openrouter", true),
        ] {
            assert_eq!(is_so(&it, &format!("omp {command}")), Some(so), "{command}");
        }
    }

    /// The terminal of a sign-in goes when it has come about. OMP could answer already, so that says nothing of a second one.
    #[test]
    fn what_omp_uses_its_models_say_and_each_is_signed_in_to_and_out_of_by_itself() {
        let model = |id: &str| model(id, id);
        let models = ["anthropic/claude-opus-5-6", "openai-codex/gpt-6.2-sol", "anthropic/claude-fable-5-2"].map(model);
        let mut it = AgentInfo { name: "omp".into(), models: models.into(), ..AgentInfo::default() };
        assert_eq!(used(&it), [("anthropic", "Claude".to_owned()), ("openai-codex", "ChatGPT".into())]);
        for own in ["omp", r#"& "C:\Mira's\omp.exe""#] {
            it.sign_in = format!("{own} login");
            for (command, so) in [
                ("login xai-oauth", Some(false)),
                ("login anthropic", Some(true)),
                ("auth-broker logout anthropic", Some(false)),
                ("auth-broker logout xai-oauth", Some(true)),
                // Its own list, in which one may have chosen anything.
                ("login", None),
                ("update", None),
            ] {
                assert_eq!(is_so(&it, &format!("{own} {command}")), so, "{command}");
            }
            let out = signs_out_of(&it, "anthropic");
            assert_eq!(out, Some(format!("{own} auth-broker logout anthropic")));
        }
        // The models of any other program are its own.
        (it.name, it.sign_in) = ("codex".into(), "codex login".into());
        assert_eq!(
            (used(&it), signs_out_of(&it, "anthropic"), is_so(&it, "codex login anthropic")),
            (vec![], None, None)
        );
        for it in &USES {
            assert!(it.name() != it.id && !it.pays.is_empty(), "{it:?}");
        }
    }

    /// Windows PowerShell draws a bar for each piece that comes, and the download waits for that. The installers of the others
    /// switch it off themselves. That of OMP does not, and it brings the most.
    #[cfg(windows)]
    #[test]
    fn omp_comes_without_the_bar_that_holds_up_its_download() {
        let place = tempfile::tempdir().unwrap();
        let script = place.path().join("install.ps1");
        // It loads in a function, as that of OMP does.
        std::fs::write(&script, "function Loads { \"the bar: $ProgressPreference\" }\nLoads\n").unwrap();
        let line = known("omp").unwrap().windows;
        let line = line.replace("irm https://omp.sh/install.ps1", &format!("Get-Content -Raw '{}'", script.display()));
        // Nova types it into a PowerShell, which reads it first.
        let out = std::process::Command::new("powershell").args(["-NoProfile", "-Command", &line]).output().unwrap();
        let said = String::from_utf8_lossy(&out.stdout).into_owned();
        assert!(said.contains("the bar: SilentlyContinue"), "{line}: {said} {}", String::from_utf8_lossy(&out.stderr));
    }

||||||| 8ce786ddd7
=======
    #[test]
    fn opencode_can_be_installed_and_used_before_a_provider_is_connected() {
        let it = known("opencode").unwrap();
        assert_eq!(it.unix, "npm install -g @opencode/cli@latest");
        assert_eq!(it.windows, "npm.cmd install -g @opencode/cli@latest");
        assert_eq!(under("opencode"), "Free models");
        assert!(!wants_key("opencode") && !asks("opencode", false));
        assert!(asks("opencode", true));
        assert_eq!(page("opencode"), Some("https://opencode.ai/docs/"));
        let info = AgentInfo {
            name: "opencode".into(),
            sign_in: "'/My tools/opencode' auth login".into(),
            ..Default::default()
        };
        assert_eq!(updates(&info).as_deref(), Some("'/My tools/opencode' upgrade"));
    }

>>>>>>> as-it-was
    /// The terminal in which it runs is folded, and what Nova types next is the sign-in.
    #[cfg(unix)]
    #[test]
    fn no_installer_asks_something_at_its_end_where_nobody_sees_it() {
        use std::os::unix::fs::PermissionsExt;
        let place = tempfile::tempdir().unwrap();
        let curl = place.path().join("curl");
        // In the place of each script: what it looks at before it asks.
        let script = r#"echo 'echo "asks no: $CODEX_NON_INTERACTIVE"; case ":$PATH:" in *":$HOME/.local/bin:"*) echo "on the way";; esac'"#;
        std::fs::write(&curl, format!("#!/bin/sh\n{script}\n")).unwrap();
        std::fs::set_permissions(&curl, std::fs::Permissions::from_mode(0o755)).unwrap();
        for (agent, says) in [("codex", "asks no: 1"), ("copilot", "on the way")] {
            let path = format!("{}:/usr/bin:/bin", place.path().display());
            let line = known(agent).unwrap().unix;
            let out = std::process::Command::new("/bin/sh")
                .args(["-c", line])
                .envs([("PATH", &*path), ("HOME", "/home/mira")])
                .output()
                .unwrap();
            let said = String::from_utf8_lossy(&out.stdout).into_owned();
            assert!(said.contains(says), "{agent}: {said}");
        }
    }
}
