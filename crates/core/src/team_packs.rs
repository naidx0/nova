//! Built-in token-free starter Team Packs (`docs/plans/NOVA-TEAM-PILOTS-ARCHITECTURE.md` section 2).
//!
//! Each pack is a valid `.nova-team.json` [`TeamFile`] (zero secrets, routines always paused)
//! paired with declarative [`ConnectorRequirement`] entries and fail-closed `ask_before` gates
//! applied upon installation.

use crate::connectors::{
    pilot_missing_connectors, set_pilot_required_connectors, ConnectorRequirement,
    MissingConnector, Scope,
};
use crate::store::Store;
use crate::teamfile::{self, FileChannel, FilePilot, FileRoutine, FileVoice, TeamFile, VERSION};
use crate::teammates::{handle_of, Head};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::Path;

/// One built-in starter Team Pack.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TeamPack {
    pub id: String,
    pub name: String,
    pub description: String,
    pub team_file: TeamFile,
    /// Declarative required connectors keyed by Pilot handle (e.g. `"inbox"`, `"pr-bot"`).
    pub required_connectors: BTreeMap<String, Vec<ConnectorRequirement>>,
    /// Fail-closed `ask_before` guardrail words keyed by Pilot handle.
    pub ask_before: BTreeMap<String, Vec<String>>,
}

/// Summary returned after installing a [`TeamPack`] into a [`Store`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TeamPackInstallReport {
    pub pack_id: String,
    pub imported_pilots: Vec<String>,
    pub missing_connectors: BTreeMap<String, Vec<MissingConnector>>,
}

impl TeamPack {
    /// Serialize the pack's portable `.nova-team.json` and verify it passes strict [`teamfile::read`].
    pub fn to_teamfile_json(&self) -> Result<String, String> {
        let mut json = serde_json::to_string_pretty(&self.team_file).map_err(|e| e.to_string())?;
        json.push('\n');
        let _ = teamfile::read(&json)?;
        Ok(json)
    }

    /// Atomically install this pack through [`Store::team_plan`] + [`Store::team_import`],
    /// then attach declarative required connectors and fail-closed `ask_before` gates.
    pub fn install_into(
        &self,
        store: &Store,
        home: Option<&Path>,
        person: &str,
    ) -> Result<TeamPackInstallReport, String> {
        let plan = store.team_plan(&self.team_file, home)?;
        let imported = store.team_import(&plan, home, person)?;
        let mut missing_connectors = BTreeMap::new();
        for pilot_id in &imported.pilots {
            if let Some(mut mate) = store.teammate(pilot_id).map_err(|e| e.to_string())? {
                let handle = handle_of(&mate.name);
                if let Some(reqs) = self
                    .required_connectors
                    .get(pilot_id)
                    .or_else(|| self.required_connectors.get(&handle))
                {
                    set_pilot_required_connectors(&mut mate, reqs.clone());
                }
                if let Some(asks) = self
                    .ask_before
                    .get(pilot_id)
                    .or_else(|| self.ask_before.get(&handle))
                {
                    mate.pilot.ask_before = asks.clone();
                }
                store.put_teammate(&mate).map_err(|e| e.to_string())?;
                let missing = pilot_missing_connectors(store, pilot_id)?;
                if !missing.is_empty() {
                    missing_connectors.insert(pilot_id.clone(), missing);
                }
            }
        }
        Ok(TeamPackInstallReport {
            pack_id: self.id.clone(),
            imported_pilots: imported.pilots,
            missing_connectors,
        })
    }
}

fn paused_routine(prompt: &str, every_minutes: u32) -> FileRoutine {
    FileRoutine {
        prompt: prompt.into(),
        every_minutes: Some(every_minutes),
        on: None,
        at: None,
        paused: true,
    }
}

/// Engineering Pack: `@pr-bot`, `@shipper`, `@oncall`, `@scout`.
pub fn engineering_pack() -> TeamPack {
    let team_file = TeamFile {
        nova_team: VERSION,
        name: "Engineering Pack".into(),
        pilots: vec![
            FilePilot {
                name: "PR-Bot".into(),
                role: "review".into(),
                job: "Run targeted checks on open PRs and post a concise diff review with check tally.".into(),
                instructions: Some(
                    "Read the diff cold, run targeted tests on the fastest capable machine, and summarize findings with file and line numbers. Never merge or force-push without owner approval.".into(),
                ),
                done_when: Some("Diff reviewed, checks tallied, and every finding cites a file and line.".into()),
                rules: vec!["Never merge or force-push without owner approval.".into()],
                routing: Some("PR diff reviews and targeted CI checks".into()),
                voice: Some(FileVoice {
                    reply_words: Some(120),
                    cite: Some(true),
                    asks: Some("decide_and_note".into()),
                    tone: vec!["direct".into(), "calm".into()],
                }),
                agent: "claude".into(),
                model: Some("sonnet".into()),
                effort: Some("high".into()),
                color: "#0A84FF".into(),
                head: Head::Hexagon,
                skills: vec![],
                tools: None,
                routine: Some(paused_routine(
                    "Check open pull requests for new commits and post a concise review summary.",
                    60,
                )),
            },
            FilePilot {
                name: "Shipper".into(),
                role: "release".into(),
                job: "Prepare pre-release checklists, verify gates and footprint, and draft release notes.".into(),
                instructions: Some(
                    "Verify release gates and footprint budgets, prepare a pre-release checklist artifact, and draft release notes. Always ask before tagging, publishing, or deploying.".into(),
                ),
                done_when: Some("Checklist verified and release notes drafted.".into()),
                rules: vec!["Tag, publish, and deploy always ask the owner.".into()],
                routing: Some("Releases, tags, changelogs, and deployment checks".into()),
                voice: Some(FileVoice {
                    reply_words: Some(120),
                    cite: Some(true),
                    asks: Some("ask_when_unclear".into()),
                    tone: vec!["precise".into()],
                }),
                agent: "claude".into(),
                model: Some("sonnet".into()),
                effort: Some("high".into()),
                color: "#30D158".into(),
                head: Head::Square,
                skills: vec![],
                tools: None,
                routine: Some(paused_routine(
                    "Review merged commits since the last tag and update the draft release checklist.",
                    240,
                )),
            },
            FilePilot {
                name: "Oncall".into(),
                role: "ops".into(),
                job: "Correlate error spikes against recent commits and prepare an isolated repro timeline.".into(),
                instructions: Some(
                    "Correlate stack traces against recent commits, open an isolated repro investigation, and post an incident timeline. Always ask before restarting, rolling back, or running production shell commands.".into(),
                ),
                done_when: Some("Incident timeline posted with suspected commit and repro steps.".into()),
                rules: vec!["Restart, rollback, or prod shell always asks the owner.".into()],
                routing: Some("Error spikes, logs correlation, and incident triage".into()),
                voice: Some(FileVoice {
                    reply_words: Some(140),
                    cite: Some(true),
                    asks: Some("decide_and_note".into()),
                    tone: vec!["calm".into(), "factual".into()],
                }),
                agent: "claude".into(),
                model: Some("sonnet".into()),
                effort: Some("high".into()),
                color: "#FF9F0A".into(),
                head: Head::Diamond,
                skills: vec![],
                tools: None,
                routine: Some(paused_routine(
                    "Check recent error alerts and summarize any new spikes since the last digest.",
                    30,
                )),
            },
            FilePilot {
                name: "Scout".into(),
                role: "architecture".into(),
                job: "Audit PRs for architecture and contract drift and answer codebase questions.".into(),
                instructions: Some(
                    "Check AGENTS.md, CORE-API.md, and formal specs for contract drift. Stay read-only by default and cite exact file paths.".into(),
                ),
                done_when: Some("Question answered or drift audit complete with exact file citations.".into()),
                rules: vec!["Read-only by default.".into()],
                routing: Some("Codebase architecture, specs, and contract drift audits".into()),
                voice: Some(FileVoice {
                    reply_words: Some(120),
                    cite: Some(true),
                    asks: Some("decide_and_note".into()),
                    tone: vec!["analytical".into()],
                }),
                agent: "claude".into(),
                model: Some("haiku".into()),
                effort: None,
                color: "#5E5CE6".into(),
                head: Head::Circle,
                skills: vec![],
                tools: Some(vec!["Read".into(), "Grep".into(), "Glob".into()]),
                routine: None,
            },
        ],
        channels: vec![
            FileChannel {
                name: "engineering".into(),
                pilots: vec!["PR-Bot".into(), "Scout".into(), "Shipper".into()],
            },
            FileChannel {
                name: "ops".into(),
                pilots: vec!["Oncall".into(), "Shipper".into()],
            },
        ],
    };

    let mut required_connectors = BTreeMap::new();
    required_connectors.insert(
        "pr-bot".into(),
        vec![ConnectorRequirement {
            slug: "github".into(),
            scopes: vec![Scope::Read, Scope::Write],
            always_ask_tools: vec!["merge_pull_request".into(), "merge_pr".into()],
        }],
    );
    required_connectors.insert(
        "shipper".into(),
        vec![ConnectorRequirement {
            slug: "github".into(),
            scopes: vec![Scope::Read, Scope::Write],
            always_ask_tools: vec!["merge_pull_request".into(), "create_release".into()],
        }],
    );
    required_connectors.insert(
        "oncall".into(),
        vec![
            ConnectorRequirement {
                slug: "sentry".into(),
                scopes: vec![Scope::Read],
                always_ask_tools: vec![],
            },
            ConnectorRequirement {
                slug: "github".into(),
                scopes: vec![Scope::Read],
                always_ask_tools: vec![],
            },
            ConnectorRequirement {
                slug: "gmail".into(),
                scopes: vec![Scope::Read],
                always_ask_tools: vec!["send_email".into()],
            },
        ],
    );

    let mut ask_before = BTreeMap::new();
    ask_before.insert("pr-bot".into(), vec!["merge".into()]);
    ask_before.insert("shipper".into(), vec!["merge".into(), "publish".into()]);
    ask_before.insert("oncall".into(), vec!["delete".into(), "email".into()]);

    TeamPack {
        id: "engineering".into(),
        name: "Engineering Pack".into(),
        description: "PR reviews, release verification, on-call triage, and architecture audits."
            .into(),
        team_file,
        required_connectors,
        ask_before,
    }
}

/// Founder / GTM Pack: `@inbox`, `@product`, `@design`, `@writer`.
pub fn founder_gtm_pack() -> TeamPack {
    let team_file = TeamFile {
        nova_team: VERSION,
        name: "Founder / GTM Pack".into(),
        pilots: vec![
            FilePilot {
                name: "Inbox".into(),
                role: "triage".into(),
                job: "Prepare morning email digests, label urgent threads, and draft replies.".into(),
                instructions: Some(
                    "Summarize urgent customer and partner email threads, organize labels, and prepare clear reply drafts. Never send an email without explicit owner approval.".into(),
                ),
                done_when: Some("Digest prepared and reply drafts ready for review.".into()),
                rules: vec!["Sending email always asks the owner.".into()],
                routing: Some("Email triage, morning digests, and reply drafts".into()),
                voice: Some(FileVoice {
                    reply_words: Some(100),
                    cite: Some(true),
                    asks: Some("ask_when_unclear".into()),
                    tone: vec!["concise".into(), "warm".into()],
                }),
                agent: "claude".into(),
                model: Some("sonnet".into()),
                effort: None,
                color: "#FF375F".into(),
                head: Head::Rounded,
                skills: vec![],
                tools: None,
                routine: Some(paused_routine(
                    "Compile a morning digest of urgent unread emails and draft replies for top threads.",
                    120,
                )),
            },
            FilePilot {
                name: "Product".into(),
                role: "product".into(),
                job: "Synthesize customer signals into structured specs ready for coding handoff.".into(),
                instructions: Some(
                    "Synthesize customer feedback, issues, and workspace notes into crisp product specs with acceptance criteria ready for a coding thread.".into(),
                ),
                done_when: Some("Spec artifact written with user impact and acceptance criteria.".into()),
                rules: vec!["Scope external issue edits carefully.".into()],
                routing: Some("Customer signal synthesis and product specifications".into()),
                voice: Some(FileVoice {
                    reply_words: Some(140),
                    cite: Some(true),
                    asks: Some("decide_and_note".into()),
                    tone: vec!["structured".into()],
                }),
                agent: "claude".into(),
                model: Some("sonnet".into()),
                effort: Some("high".into()),
                color: "#BF5AF2".into(),
                head: Head::Octagon,
                skills: vec![],
                tools: None,
                routine: Some(paused_routine(
                    "Synthesize this week's customer feedback into top product themes.",
                    1440,
                )),
            },
            FilePilot {
                name: "Design".into(),
                role: "design".into(),
                job: "Audit preview builds for contrast, spacing, and token parity in light and dark modes.".into(),
                instructions: Some(
                    "Inspect preview builds in both light and dark modes for WCAG AA contrast, spacing, and design token parity. Produce concise visual QA notes.".into(),
                ),
                done_when: Some("Light and dark preview audited with concrete spacing and contrast notes.".into()),
                rules: vec!["Read-only inspection and artifact output.".into()],
                routing: Some("UI contrast, spacing, and light/dark visual QA".into()),
                voice: Some(FileVoice {
                    reply_words: Some(100),
                    cite: Some(true),
                    asks: Some("decide_and_note".into()),
                    tone: vec!["sharp".into(), "calm".into()],
                }),
                agent: "claude".into(),
                model: Some("sonnet".into()),
                effort: None,
                color: "#64D2FF".into(),
                head: Head::Triangle,
                skills: vec![],
                tools: None,
                routine: None,
            },
            FilePilot {
                name: "Writer".into(),
                role: "writing".into(),
                job: "Turn merged PRs and git history into accurate changelogs, release posts, and updates.".into(),
                instructions: Some(
                    "Base every changelog, release post, and customer update on real merged PRs and commits. Never invent shipped features. Always ask before publishing externally.".into(),
                ),
                done_when: Some("Draft matches merged commits and is ready for owner review.".into()),
                rules: vec!["External publish always asks the owner.".into()],
                routing: Some("Changelogs, release posts, and customer updates".into()),
                voice: Some(FileVoice {
                    reply_words: Some(150),
                    cite: Some(true),
                    asks: Some("decide_and_note".into()),
                    tone: vec!["clear".into(), "grounded".into()],
                }),
                agent: "claude".into(),
                model: Some("sonnet".into()),
                effort: None,
                color: "#FFD60A".into(),
                head: Head::Square,
                skills: vec![],
                tools: None,
                routine: None,
            },
        ],
        channels: vec![
            FileChannel {
                name: "launch".into(),
                pilots: vec!["Inbox".into(), "Product".into(), "Writer".into()],
            },
            FileChannel {
                name: "design-review".into(),
                pilots: vec!["Design".into(), "Product".into()],
            },
        ],
    };

    let mut required_connectors = BTreeMap::new();
    required_connectors.insert(
        "inbox".into(),
        vec![
            ConnectorRequirement {
                slug: "gmail".into(),
                scopes: vec![Scope::Read, Scope::Draft],
                always_ask_tools: vec!["send_email".into()],
            },
            ConnectorRequirement {
                slug: "calendar".into(),
                scopes: vec![Scope::Read],
                always_ask_tools: vec![],
            },
        ],
    );
    required_connectors.insert(
        "product".into(),
        vec![
            ConnectorRequirement {
                slug: "linear".into(),
                scopes: vec![Scope::Read, Scope::Write],
                always_ask_tools: vec![],
            },
            ConnectorRequirement {
                slug: "gmail".into(),
                scopes: vec![Scope::Read],
                always_ask_tools: vec!["send_email".into()],
            },
        ],
    );

    let mut ask_before = BTreeMap::new();
    ask_before.insert("inbox".into(), vec!["email".into()]);
    ask_before.insert("writer".into(), vec!["publish".into()]);

    TeamPack {
        id: "founder-gtm".into(),
        name: "Founder / GTM Pack".into(),
        description:
            "Inbox triage, product specs, light/dark design QA, and grounded release writing."
                .into(),
        team_file,
        required_connectors,
        ask_before,
    }
}

/// All built-in starter Team Packs.
pub fn starter_packs() -> Vec<TeamPack> {
    vec![engineering_pack(), founder_gtm_pack()]
}

/// Look up a built-in starter Team Pack by id (`"engineering"` or `"founder-gtm"`).
pub fn starter_pack(id: &str) -> Option<TeamPack> {
    starter_packs().into_iter().find(|p| p.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connectors::{
        allowed, pilot_grant_connector, pilot_missing_connectors, pilot_tool_requires_approval,
        validate as validate_connector, Draft as ConnectorDraft, Kind,
    };
    use crate::proof::scan_secrets;

    #[test]
    fn team_pack_round_trips_via_nova_team_json_with_zero_secrets_and_paused_routines() {
        for pack in starter_packs() {
            let json = pack
                .to_teamfile_json()
                .expect("starter pack serializes to valid .nova-team.json");
            assert_eq!(
                scan_secrets(&json).count,
                0,
                "pack {} must contain zero secrets",
                pack.id
            );
            assert!(
                !json.contains('\u{00B7}'),
                "pack {} must contain zero middle dots",
                pack.id
            );

            let parsed = teamfile::read(&json).expect("starter pack parses via teamfile::read");
            assert_eq!(parsed, pack.team_file);

            for p in &parsed.pilots {
                if let Some(r) = &p.routine {
                    assert!(r.paused, "routine for {} must always be paused", p.name);
                }
            }

            let store = Store::memory_db().unwrap();
            let report = pack
                .install_into(&store, None, "Me")
                .expect("pack installs cleanly");
            assert_eq!(report.imported_pilots.len(), 4);
        }

        // Verify exact expected handles for both packs.
        let eng = engineering_pack();
        let eng_handles: Vec<String> = eng
            .team_file
            .pilots
            .iter()
            .map(|p| handle_of(&p.name))
            .collect();
        assert_eq!(eng_handles, vec!["pr-bot", "shipper", "oncall", "scout"]);

        let gtm = founder_gtm_pack();
        let gtm_handles: Vec<String> = gtm
            .team_file
            .pilots
            .iter()
            .map(|p| handle_of(&p.name))
            .collect();
        assert_eq!(gtm_handles, vec!["inbox", "product", "design", "writer"]);
    }

    #[test]
    fn pilot_gmail_and_github_missing_connector_grant_and_fail_closed_gating() {
        let store = Store::memory_db().unwrap();
        let eng_report = engineering_pack().install_into(&store, None, "Me").unwrap();
        let gtm_report = founder_gtm_pack().install_into(&store, None, "Me").unwrap();

        // 1. Before connecting Gmail or GitHub, @inbox and @pr-bot report missing connectors.
        let inbox_missing = pilot_missing_connectors(&store, "inbox").unwrap();
        assert!(
            inbox_missing
                .iter()
                .any(|m| m.slug == "gmail" && m.connector_id.is_none() && m.not_enabled_for_pilot),
            "expected missing gmail connector for @inbox, got {inbox_missing:?}"
        );
        assert!(gtm_report.missing_connectors.contains_key("inbox"));

        let pr_missing = pilot_missing_connectors(&store, "pr-bot").unwrap();
        assert!(
            pr_missing
                .iter()
                .any(|m| m.slug == "github" && m.connector_id.is_none() && m.not_enabled_for_pilot),
            "expected missing github connector for @pr-bot, got {pr_missing:?}"
        );
        assert!(eng_report.missing_connectors.contains_key("pr-bot"));

        // 1b. Item 10: each missing connector is one structured Setup Card for the Pilot's chat, with no link (1140):
        // the card's Connect works from the slug and the row id only.
        let cards = crate::connectors::setup_cards(&store, "inbox").unwrap();
        assert_eq!(cards.len(), inbox_missing.len());
        let gmail_card = cards
            .iter()
            .find_map(|e| match e {
                crate::event::AgentEvent::Widget { kind, data }
                    if kind == crate::connectors::SETUP_KIND && data["slug"] == "gmail" =>
                {
                    Some(data.clone())
                }
                _ => None,
            })
            .expect("a gmail Setup Card");
        assert_eq!(gmail_card["pilot"], "inbox");
        assert_eq!(gmail_card["pilot_name"], "Inbox");
        assert_eq!(gmail_card["connector"], serde_json::Value::Null);
        assert_eq!(gmail_card["needs_install"], true);
        assert!(gmail_card["missing_scopes"]
            .as_array()
            .is_some_and(|a| !a.is_empty()));
        let text = gmail_card.to_string();
        assert!(!text.contains("http") && !text.contains("link"), "{text}");
        assert!(crate::connectors::setup_cards(&store, "nobody").is_err());

        // 2. Register Gmail (stdio catalogue package) and GitHub (HTTP catalogue URL).
        let gmail = validate_connector(
            &ConnectorDraft {
                name: "Gmail".into(),
                kind: Kind::Stdio,
                command: "npx".into(),
                args: vec!["-y".into(), "@gongrzhe/server-gmail-autoauth-mcp".into()],
                url: String::new(),
            },
            &[],
            &[],
        )
        .unwrap();
        store.put_connector(&gmail).unwrap();

        let github = validate_connector(
            &ConnectorDraft {
                name: "GitHub".into(),
                kind: Kind::Http,
                command: String::new(),
                args: vec![],
                url: "https://api.githubcopilot.com/mcp".into(),
            },
            &[],
            std::slice::from_ref(&gmail),
        )
        .unwrap();
        store.put_connector(&github).unwrap();

        // 3. Real-time grant for @inbox (Read + Draft on Gmail).
        let granted_gmail =
            pilot_grant_connector(&store, "inbox", &gmail.id, &[Scope::Read, Scope::Draft])
                .unwrap();
        assert_eq!(granted_gmail.teammates.get("inbox"), Some(&true));
        assert!(granted_gmail.grants.contains(&Scope::Read));
        assert!(granted_gmail.grants.contains(&Scope::Draft));
        assert!(!granted_gmail.never_ask_sends);

        // Gmail is no longer missing for @inbox (only calendar remains missing).
        let inbox_after = pilot_missing_connectors(&store, "inbox").unwrap();
        assert!(inbox_after.iter().all(|m| m.slug != "gmail"));
        assert!(
            crate::connectors::setup_cards(&store, "inbox")
                .unwrap()
                .iter()
                .all(|e| !matches!(e, crate::event::AgentEvent::Widget { data, .. } if data["slug"] == "gmail")),
            "a granted connector's card is gone"
        );

        // Fail-closed Gmail gating: read_email and draft_email allowed without approval;
        // send_email is ALWAYS gated (both when Send is off AND even if Send is granted).
        let inbox_pilot = store.teammate("inbox").unwrap().unwrap();
        assert!(allowed(&granted_gmail, "read_email", None));
        assert!(allowed(&granted_gmail, "draft_email", None));
        assert!(!allowed(&granted_gmail, "send_email", None));
        assert!(!pilot_tool_requires_approval(
            &granted_gmail,
            "read_email",
            &inbox_pilot
        ));
        assert!(!pilot_tool_requires_approval(
            &granted_gmail,
            "draft_email",
            &inbox_pilot
        ));
        assert!(pilot_tool_requires_approval(
            &granted_gmail,
            "send_email",
            &inbox_pilot
        ));

        let granted_gmail_with_send =
            pilot_grant_connector(&store, "inbox", &gmail.id, &[Scope::Send]).unwrap();
        assert!(
            !granted_gmail_with_send.never_ask_sends,
            "pilot_grant_connector must never turn on never_ask_sends"
        );
        assert!(
            pilot_tool_requires_approval(&granted_gmail_with_send, "send_email", &inbox_pilot),
            "send_email must stay gated under AUTO_ASKS even when Send scope is granted"
        );

        // 4. Real-time grant for @pr-bot (Read + Write on GitHub).
        let granted_github =
            pilot_grant_connector(&store, "pr-bot", &github.id, &[Scope::Read, Scope::Write])
                .unwrap();
        assert_eq!(granted_github.teammates.get("pr-bot"), Some(&true));
        assert!(pilot_missing_connectors(&store, "pr-bot")
            .unwrap()
            .is_empty());

        // Fail-closed GitHub gating: reading diffs and commenting allowed, merge_pull_request / merge_pr ALWAYS gated.
        let pr_pilot = store.teammate("pr-bot").unwrap().unwrap();
        assert!(!pilot_tool_requires_approval(
            &granted_github,
            "get_pull_request_diff",
            &pr_pilot
        ));
        assert!(!pilot_tool_requires_approval(
            &granted_github,
            "add_issue_comment",
            &pr_pilot
        ));
        assert!(pilot_tool_requires_approval(
            &granted_github,
            "merge_pull_request",
            &pr_pilot
        ));
        assert!(pilot_tool_requires_approval(
            &granted_github,
            "merge_pr",
            &pr_pilot
        ));
    }
}
