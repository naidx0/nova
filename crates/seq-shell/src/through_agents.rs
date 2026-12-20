//! No client IDs or client secrets: the person's agents drive the connections, one click, connecting with Claude,
//! Codex or Antigravity. Gmail, Google Drive, Google Calendar and Slack reach Pilots through the person's agent: Claude
//! Code's claude.ai connectors, which `claude mcp list` reports ([`crate::subscription`] reads it) and every Claude Code
//! run loads (Nova adds `--strict-mcp-config` only to a run held to reads, a friend's run, or when the person asked for
//! Nova's list alone), or a server of the agent's own config for the service.

/// The services Pilots reach through an agent, by their Tools row's id: claude.ai's name for each and its server's host.
pub const SERVICES: [(&str, &str, &str); 4] = [
    ("gmail", "Gmail", "gmailmcp.googleapis.com"),
    ("drive", "Google Drive", "drivemcp.googleapis.com"),
    ("calendar", "Google Calendar", "calendarmcp.googleapis.com"),
    // R2: Slack too. A Slack sign-in of Nova's own would need an app registered under the owner's name and a client
    // secret, which a public repository cannot hold.
    ("slack", "Slack", "mcp.slack.com"),
];

/// The agents a service can come through, in the picker's order: the provider's id, its name, and where its connectors
/// are added (Antigravity adds them in its app, under Customizations; its docs page says where).
pub const AGENTS: [(&str, &str, &str); 3] = [
    ("claude", "Claude", "https://claude.ai/settings/connectors"),
    ("codex", "Codex", "https://chatgpt.com/#settings/Connectors"),
    (
        "antigravity",
        "Antigravity",
        "https://antigravity.google/docs/mcp",
    ),
];

/// Where `agent`'s connectors are added.
pub fn connectors_page(agent: &str) -> Option<&'static str> {
    AGENTS.iter().find(|a| a.0 == agent).map(|a| a.2)
}

/// The [`SERVICES`] among `hosted` (server, URL, connected) that are connected, by claude.ai's name or the server's host.
pub fn connected_services(hosted: &[(String, String, bool)]) -> Vec<&'static str> {
    let named =
        |server: &str, s: &(&str, &str, &str)| crate::subscription::display_name(server) == s.1;
    SERVICES
        .iter()
        .filter(|s| {
            hosted
                .iter()
                .any(|(server, url, on)| *on && (named(server, s) || url.contains(s.2)))
        })
        .map(|s| s.0)
        .collect()
}

/// Whether an agent's own server `name` at `url` (or command) is service `s`: named for it ("gmail",
/// "google-calendar") or at its server's host.
fn serves(name: &str, url: &str, s: &(&str, &str, &str)) -> bool {
    let squash = |s: &str| -> String {
        s.chars()
            .filter(char::is_ascii_alphanumeric)
            .collect::<String>()
            .to_ascii_lowercase()
    };
    let n = squash(name);
    n == s.0 || n == squash(s.1) || (!url.is_empty() && url.contains(s.2))
}

/// The [`SERVICES`] Codex's own `config.toml` sets up, by an `[mcp_servers.<name>]` that [`serves`] one. Codex keeps
/// its sign-ins to itself, so set up is all Nova reads.
pub fn codex_services(servers: &[crate::mcp_import::Found]) -> Vec<&'static str> {
    SERVICES
        .iter()
        .filter(|s| servers.iter().any(|f| serves(&f.name, &f.url, s)))
        .map(|s| s.0)
        .collect()
}

/// The [`SERVICES`] Claude Code's own `mcp list` says are connected: a claude.ai connector, or a server of the person's
/// own in Claude Code's config that [`serves`] one.
pub fn claude_services(list: &str) -> Vec<&'static str> {
    use crate::subscription::{hosted_line, own_line};
    let hosted = connected_services(&list.lines().filter_map(hosted_line).collect::<Vec<_>>());
    let own: Vec<_> = list.lines().filter_map(own_line).filter(|l| l.2).collect();
    SERVICES
        .iter()
        .filter(|s| hosted.contains(&s.0) || own.iter().any(|(n, u, _)| serves(n, u, s)))
        .map(|s| s.0)
        .collect()
}

/// Codex's own `config.toml` (`$CODEX_HOME`, else `~/.codex`).
fn codex_config(live: &crate::live::Live) -> std::path::PathBuf {
    crate::mcp_import::Source::Codex.path(&crate::mcp_import::Homes::here(live.home.clone()))
}

/// The servers Codex's own `config.toml` lists, read as the import reads it; no variable's value is looked up.
fn codex_servers(live: &crate::live::Live) -> Vec<crate::mcp_import::Found> {
    let Ok(text) = std::fs::read_to_string(codex_config(live)) else {
        return Vec::new();
    };
    let entries = crate::mcp_import::parse_codex(&text, &|_| None).unwrap_or_default();
    entries.into_iter().map(|e| e.found).collect()
}

/// What Remove did for one agent's service.
#[derive(Debug, PartialEq, Eq)]
pub enum Removal {
    /// The agent's own CLI took its entry out (`mcp remove`).
    Removed,
    /// The agent keeps it where only the person can take it out (a claude.ai connector): its page.
    OnPage(&'static str),
}

/// The agent CLI of `kind` found on this computer.
fn cli(live: &crate::live::Live, kind: &str) -> Option<std::path::PathBuf> {
    live.detected()
        .into_iter()
        .find(|c| c.kind == kind)
        .map(|c| c.path)
}

/// The key Connect's picks for `service` are kept under: the agents the person picked, newest first.
pub fn picked_key(service: &str) -> String {
    format!("tools.through.{service}")
}

/// One connector may fail, so people can set up several. The agents a service comes
/// through (`have`), in the order a run falls back through them when the Pilot's own agent lacks it: the person's
/// picks first, newest first, then the rest as found.
pub fn fallback_order<'a>(mut have: Vec<&'a str>, picked: &[String]) -> Vec<&'a str> {
    have.sort_by_key(|a| picked.iter().position(|p| p == a).unwrap_or(usize::MAX));
    have
}

/// The picks kept for `service`, newest first (none when nothing was picked).
fn picked(store: &sequence_core::Store, service: &str) -> Vec<String> {
    store
        .kv(&picked_key(service))
        .ok()
        .flatten()
        .and_then(|v| crate::json_from_str::<Vec<String>>(&v).ok())
        .unwrap_or_default()
}

/// The service a step's label says it used, by the name the person reads: the server after its last " in " ("Used
/// search in gmail" from Codex, "Searched threads in Gmail" from Claude Code) when it [`serves`] one. `None` for any
/// other step.
pub fn service_of_step(label: &str) -> Option<&'static str> {
    let (_, server) = label.rsplit_once(" in ")?;
    SERVICES
        .iter()
        .find(|s| serves(server.trim(), "", s))
        .map(|s| s.1)
}

/// The id of the service named `name` ("Gmail" is "gmail").
pub fn service_id(name: &str) -> Option<&'static str> {
    SERVICES.iter().find(|s| s.1 == name).map(|s| s.0)
}

/// The services the person's words name by their whole name ("check my Gmail", "my google calendar"), in
/// [`SERVICES`]' order, as (id, name).
pub fn named_in(words: &str) -> Vec<(&'static str, &'static str)> {
    let words = words.to_lowercase();
    let whole = |name: &str| {
        let name = name.to_lowercase();
        words.match_indices(&name).any(|(i, _)| {
            let before = words[..i].chars().next_back();
            let after = words[i + name.len()..].chars().next();
            !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
        })
    };
    SERVICES
        .iter()
        .filter(|s| whole(s.1))
        .map(|s| (s.0, s.1))
        .collect()
}

/// The services connected through an agent, as (service, agent): what Claude Code's own `mcp list` says (seconds:
/// callers run it off the UI thread) and the servers Codex's own `config.toml` sets up. Each service's agents come
/// in [`fallback_order`], which is also the order a run falls back through them.
pub(crate) async fn through(live: &crate::live::Live) -> Vec<(&'static str, &'static str)> {
    connections(live, live.require_provider("claude").is_ok()).await
}

async fn connections(
    live: &crate::live::Live,
    probe_claude: bool,
) -> Vec<(&'static str, &'static str)> {
    let list = if probe_claude {
        crate::subscription::claude_list(live)
            .await
            .unwrap_or_default()
    } else {
        String::new()
    };
    let found = [
        ("claude", claude_services(&list)),
        ("codex", codex_services(&codex_servers(live))),
    ];
    let store = live.store.lock().unwrap();
    SERVICES
        .iter()
        .flat_map(|s| {
            let have = found
                .iter()
                .filter(|f| f.1.contains(&s.0))
                .map(|f| f.0)
                .collect();
            fallback_order(have, &picked(&store, s.0))
                .into_iter()
                .map(move |a| (s.0, a))
        })
        .collect()
}

/// The agents on this computer a service can come through, in [`AGENTS`]' order: each one whose CLI was found, and
/// Codex when its app is installed.
pub fn agents_in(
    found: &[sequence_core::detect::DetectedCli],
    codex_app: bool,
) -> Vec<&'static str> {
    AGENTS
        .iter()
        .map(|a| a.0)
        .filter(|id| found.iter().any(|d| d.kind == *id) || (*id == "codex" && codex_app))
        .collect()
}

impl crate::Api {
    /// The agents on this computer that Gmail, Drive and Calendar can come through (Connect's picker).
    pub fn tools_agents(&self) -> Vec<&'static str> {
        let found = self.live.get().map(|l| l.detected()).unwrap_or_default();
        agents_in(
            &found,
            std::path::Path::new("/Applications/Codex.app").exists(),
        )
    }

    /// Keeps Connect's pick: `agent` is the one `service` comes through first when a run falls back. Answers where the
    /// person adds the service: `agent`'s connectors page.
    pub fn tools_through_pick(&self, service: String, agent: String) -> crate::R<&'static str> {
        let s = SERVICES
            .iter()
            .find(|s| s.0 == service)
            .ok_or("That is not a service agents bring.")?;
        let a = AGENTS
            .iter()
            .find(|a| a.0 == agent)
            .ok_or("That is not an agent services come through.")?;
        let store = self.store.lock().unwrap();
        let mut picks = vec![a.0.to_string()];
        picks.extend(picked(&store, s.0).into_iter().filter(|p| p != a.0));
        let v = crate::json_to_string(&picks).map_err(crate::e)?;
        store.set_kv(&picked_key(s.0), &v).map_err(crate::e)?;
        Ok(a.2)
    }

    /// Manage's delete of just Claude or Codex means exactly that one. Takes `service` out
    /// of `agent` alone, through that agent's own CLI, so its own config loses that one entry: Codex's `mcp remove`
    /// for each `[mcp_servers]` entry that serves it (with `CODEX_HOME` at the file Nova read), Claude Code's for each
    /// server of its own. Nova never writes an agent's config itself. A claude.ai connector, which only the person can
    /// take out of their account, and Antigravity's, which no CLI reaches, answer with the agent's page.
    pub async fn tools_through_remove(&self, service: String, agent: String) -> crate::R<Removal> {
        let s = *SERVICES
            .iter()
            .find(|s| s.0 == service)
            .ok_or("That is not a service agents bring.")?;
        let a = *AGENTS
            .iter()
            .find(|a| a.0 == agent)
            .ok_or("That is not an agent services come through.")?;
        let live = self.live.get().ok_or("Nova is still starting.")?;
        let remove = |bin: std::path::PathBuf,
                      name: String,
                      env: Vec<(&'static str, std::path::PathBuf)>| {
            let cwd = live.data.clone();
            async move {
                crate::subscription::run_cli(bin, &["mcp", "remove", &name], &env, cwd)
                    .await
                    .map(|_| ())
                    .map_err(|e| format!("{} could not remove {name}: {e}", a.1))
            }
        };
        match a.0 {
            "codex" => {
                let config = codex_config(live);
                let names: Vec<String> = codex_servers(live)
                    .into_iter()
                    .filter(|f| serves(&f.name, &f.url, &s))
                    .map(|f| f.name)
                    .collect();
                if names.is_empty() {
                    return Ok(Removal::OnPage(a.2));
                }
                let bin = cli(live, "codex").ok_or("Codex is not installed.")?;
                let home = config
                    .parent()
                    .map(std::path::Path::to_path_buf)
                    .unwrap_or_default();
                for n in names {
                    remove(bin.clone(), n, vec![("CODEX_HOME", home.clone())]).await?;
                }
                Ok(Removal::Removed)
            }
            "claude" => {
                let list = crate::subscription::claude_list(live).await?;
                let own: Vec<String> = list
                    .lines()
                    .filter_map(crate::subscription::own_line)
                    .filter(|(n, u, _)| serves(n, u, &s))
                    .map(|l| l.0)
                    .collect();
                let hosted = connected_services(
                    &list
                        .lines()
                        .filter_map(crate::subscription::hosted_line)
                        .collect::<Vec<_>>(),
                )
                .contains(&s.0);
                let took = !own.is_empty();
                if took {
                    let bin = cli(live, "claude").ok_or("Claude Code is not installed.")?;
                    for n in own {
                        remove(bin.clone(), n, vec![]).await?;
                    }
                }
                // Still on the person's claude.ai account, or never in Claude Code's own config: its page.
                Ok(if hosted || !took {
                    Removal::OnPage(a.2)
                } else {
                    Removal::Removed
                })
            }
            _ => Ok(Removal::OnPage(a.2)),
        }
    }

    /// The services connected through an agent, as (service, agent), each service's agents in [`fallback_order`]
    /// ([`through`]; seconds: callers run it off the UI thread).
    pub async fn tools_through(&self) -> Vec<(&'static str, &'static str)> {
        match self.live.get() {
            // An explicit Settings scan can still discover a provider before Add.
            Some(live) => connections(live, true).await,
            None => Vec::new(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::subscription::hosted_line;

    fn read(list: &str) -> Vec<&'static str> {
        connected_services(&list.lines().filter_map(hosted_line).collect::<Vec<_>>())
    }

    /// A real `claude mcp list` (Claude Code on a Mac, the person's other servers renamed): the three Google services
    /// connected through claude.ai; Figma and a local server are no service of ours.
    #[test]
    fn claude_mcp_list_says_which_google_services_are_connected() {
        assert_eq!(
            read(include_str!("../../../tests/fixtures/claude/mcp-list.txt")),
            ["gmail", "drive", "calendar"]
        );
    }

    /// The health check's other words: a service that needs its sign-in or failed is not connected.
    /// Contract change (R2, decided: "Slack connects the way Gmail and Drive do"): claude.ai's Slack connector was no
    /// service of ours and read as nothing; it is Slack now.
    #[test]
    fn needs_sign_in_or_failed_is_not_connected() {
        let list = "claude.ai Gmail: https://gmailmcp.googleapis.com/mcp/v1 - ! Needs authentication\n\
                    claude.ai Google Drive: https://drivemcp.googleapis.com/mcp/v1 - ✘ Failed to connect\n\
                    claude.ai Google Calendar: https://calendarmcp.googleapis.com/mcp/v1 - ✔ Connected\n\
                    claude.ai Slack: https://mcp.slack.com/mcp - ✔ Connected\n";
        assert_eq!(read(list), ["calendar", "slack"]);
        assert!(read("Checking MCP server health…\n\nNo MCP servers configured.\n").is_empty());
    }

    /// Codex connects through its own MCP config. A Codex `config.toml` sets up Gmail at its host and
    /// Calendar by its server's name; Figma is no service of ours, and Drive is not set up.
    #[test]
    fn codex_config_says_which_google_services_it_sets_up() {
        let text = include_str!("../../../tests/fixtures/codex/config-google.toml");
        let servers: Vec<_> = crate::mcp_import::parse_codex(text, &|_| None)
            .unwrap()
            .into_iter()
            .map(|e| e.found)
            .collect();
        assert_eq!(servers.len(), 3, "control: the fixture parses");
        assert_eq!(codex_services(&servers), ["gmail", "calendar"]);
        assert!(codex_services(&[]).is_empty());
    }

    /// R2: Slack comes through an agent the way Gmail does, by the same rule: claude.ai's Slack connector, a server of
    /// the agent's own named for it, or one at Slack's host. Claude Code's own server "slack" and a Codex server at
    /// Slack's host both count; a server merely mentioning Slack elsewhere does not.
    #[test]
    fn slack_comes_through_an_agents_own_server_by_its_name_or_host() {
        let list = "Checking MCP server health…\n\n\
                    slack: node /opt/fake/slack.mjs - ✓ Connected\n\
                    figma: https://mcp.figma.com/mcp (HTTP) - ✓ Connected\n";
        assert_eq!(claude_services(list), ["slack"]);
        let down = "slack: node /opt/fake/slack.mjs - ✗ Failed to connect\n";
        assert!(
            claude_services(down).is_empty(),
            "a Slack server that failed brings nothing"
        );
        let text = "[mcp_servers.team-chat]\nurl = \"https://mcp.slack.com/mcp\"\n\n\
                    [mcp_servers.notes]\nurl = \"https://notes.example.com/slack-export\"\n";
        let servers: Vec<_> = crate::mcp_import::parse_codex(text, &|_| None)
            .unwrap()
            .into_iter()
            .map(|e| e.found)
            .collect();
        assert_eq!(servers.len(), 2, "control: the config parses");
        assert_eq!(codex_services(&servers), ["slack"]);
        // A step on it, and an ask that names it, read as Slack.
        assert_eq!(service_of_step("Used post_message in slack"), Some("Slack"));
        assert_eq!(service_id("Slack"), Some("slack"));
        assert_eq!(
            named_in("Post the standup in Slack, please."),
            [("slack", "Slack")]
        );
        assert!(named_in("the rope has some slackness").is_empty());
    }

    /// "If it's connected via Claude and via Codex, show both... falling back to another that has it. Save the
    /// choice." The person's picks lead, newest first; an agent picked but not connected is skipped.
    #[test]
    fn a_run_falls_back_through_the_persons_picks_first() {
        let picked = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            fallback_order(vec!["claude", "codex"], &[]),
            ["claude", "codex"]
        );
        assert_eq!(
            fallback_order(vec!["claude", "codex"], &picked(&["codex"])),
            ["codex", "claude"]
        );
        assert_eq!(
            fallback_order(vec!["claude", "codex"], &picked(&["antigravity", "codex"])),
            ["codex", "claude"]
        );
        assert_eq!(
            fallback_order(vec!["claude"], &picked(&["codex"])),
            ["claude"]
        );
        assert_eq!(picked_key("gmail"), "tools.through.gmail");
    }

    /// A run moves for a service only when a step used one or the person named one: Codex's and Claude Code's step
    /// labels for Gmail, Drive and Calendar read as the service, any other server's do not, and an ask names a service
    /// only by its whole name.
    #[test]
    fn a_step_or_an_ask_names_the_service_it_needs() {
        assert_eq!(service_of_step("Used search in gmail"), Some("Gmail"));
        assert_eq!(service_of_step("Searched threads in Gmail"), Some("Gmail"));
        assert_eq!(
            service_of_step("Listed files in Google Drive"),
            Some("Google Drive")
        );
        assert_eq!(
            service_of_step("Used list_events in google-calendar"),
            Some("Google Calendar")
        );
        assert_eq!(service_of_step("Used search in linear"), None);
        assert_eq!(service_of_step("Read src/gmail.rs"), None);
        assert_eq!(service_id("Google Drive"), Some("drive"));
        assert_eq!(
            named_in("Read my GMAIL, then check my Google Calendar."),
            [("gmail", "Gmail"), ("calendar", "Google Calendar")]
        );
        assert!(named_in("fix the gmailer module and the drive letter").is_empty());
        assert!(named_in("check my calendar").is_empty());
    }

    /// Connect's picker lists only the agents on this computer: Claude and Antigravity by their CLIs, Codex by its
    /// CLI or its app.
    #[test]
    fn the_picker_lists_only_installed_agents() {
        let cli = |kind: &str| sequence_core::detect::DetectedCli {
            kind: kind.into(),
            name: kind.into(),
            path: format!("/bin/{kind}").into(),
        };
        assert_eq!(agents_in(&[cli("claude")], false), ["claude"]);
        assert_eq!(agents_in(&[cli("claude")], true), ["claude", "codex"]);
        assert_eq!(
            agents_in(&[cli("antigravity"), cli("claude"), cli("gemini")], false),
            ["claude", "antigravity"]
        );
        assert!(agents_in(&[], false).is_empty());
        assert_eq!(
            connectors_page("claude"),
            Some("https://claude.ai/settings/connectors")
        );
    }
}
