//! Group chats: members (people and agents), usage attribution and the message envelope.
//!
//! Attribution rule (who pays for an agent's tokens):
//! - an agent added to a chat by member A bills A's plan;
//! - a person's own local coding agent bills that person, whoever put it in the chat;
//! - an agent added by another agent bills whatever the adding agent bills;
//! - anything else is unattributed. Unattributed usage is recorded as such, never billed to a guess.
//!
//! The person is the whole of who pays; an agent's `account` pin then picks which of that person's accounts
//! of its provider the run uses (bot identity is provider, account pin, owner).
//!
//! No transport lives here. `Envelope` is the wire shape a later relay slice will carry.
use crate::event::AgentEvent;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MemberKind {
    Person,
    Agent,
}

/// How an agent member came to be in the chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "how", rename_all = "snake_case")]
pub enum AgentOrigin {
    /// Added to the chat by member `by`.
    AddedBy { by: String },
    /// The person `owner`'s own local coding agent.
    LocalOf { owner: String },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatMember {
    pub id: String,
    pub kind: MemberKind,
    pub name: String,
    /// Provider id for agents ("claude", "codex", ...); `None` for people.
    #[serde(default)]
    pub agent: Option<String>,
    /// Set for agents only.
    #[serde(default)]
    pub origin: Option<AgentOrigin>,
    /// Agents only: the account scope of the owner's defaults this agent runs on (a pin like `pilot:<id>`;
    /// [`valid_account_scope`] has the four shapes). The owner still pays; the pin picks which of the owner's
    /// accounts of this provider. `None`: the scope chain resolves it (project, workspace, then global).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub account: Option<String>,
    /// Agents only: the role the agent has in this chat, one of [`ROLES`] (`None`: no fixed role). Its brief goes
    /// into the agent's prompt ([`role_brief`]).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    /// Agents only: who may call it besides the person it bills (the access grant, ticket 368 —
    /// ownership is `origin`, a different axis). `None` reads as [`BotGrant::Chat`], what agents
    /// always were.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub grant: Option<BotGrant>,
    /// Agents only: the Pilot this member is, as its owner shared it. Every copy shows the card; only the machine of
    /// the person the agent bills resolves `id`, to its own Pilot of that id.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pilot: Option<PilotCard>,
}

/// A Pilot as the chat's other people see it: its id on its owner's machine, its role and its colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PilotCard {
    pub id: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub role: String,
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub color: String,
}

/// Who may call an agent member besides its owner (ticket 368). Set and removed by the owner only.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "scope", rename_all = "snake_case")]
pub enum BotGrant {
    /// The owner only: a personal bot.
    Owner,
    /// Members of this chat.
    Chat,
    /// Members of `team`, in any chat of theirs the bot is a member of.
    Team { team: String },
}

/// The scope shapes an agent member's account pin may name: `global`, `workspace:<id>`, `project:<id>` or
/// `pilot:<id>` — the same four `seq-accounts` accepts for a default (kept in step by hand; core does not
/// import it). Anything else is refused on write, never resolved to a guess.
pub fn valid_account_scope(scope: &str) -> bool {
    scope == "global"
        || ["workspace:", "project:", "pilot:", "captain:"]
            .iter()
            .any(|p| {
                scope
                    .strip_prefix(p)
                    .is_some_and(|rest| !rest.is_empty() && rest.len() <= 200)
            })
}

impl ChatMember {
    pub fn person(id: &str, name: &str) -> Self {
        Self {
            id: id.into(),
            kind: MemberKind::Person,
            name: name.into(),
            agent: None,
            origin: None,
            account: None,
            role: None,
            grant: None,
            pilot: None,
        }
    }
    pub fn agent(id: &str, name: &str, provider: &str, origin: AgentOrigin) -> Self {
        Self {
            id: id.into(),
            kind: MemberKind::Agent,
            name: name.into(),
            agent: Some(provider.into()),
            origin: Some(origin),
            account: None,
            role: None,
            grant: None,
            pilot: None,
        }
    }
}

/// Role presets for an agent in a chat: id, the name the UI shows, and the brief the agent is given.
pub const ROLES: [(&str, &str, &str); 7] = [
    (
        "lead",
        "Lead",
        "You lead this chat: plan the work and give the person one answer. When other agents are in the chat, hand them parts of it and check what they report.",
    ),
    (
        "coding",
        "Coding",
        "Your role in this chat is coding: make the change in the project folder, run its tests and say what changed.",
    ),
    (
        "review",
        "Review",
        "Your role in this chat is review: read the change critically, run the checks and report each problem with its file and line. Do not rewrite the change unless you are asked to.",
    ),
    (
        "research",
        "Research",
        "Your role in this chat is research: find and compare sources, cite each one with its link and report what you found. Do not change files.",
    ),
    (
        "watch",
        "Watch",
        "Your role in this chat is watching: check the pages and feeds you are given and post only when a watched value crosses its threshold, with the source. Do not change files.",
    ),
    (
        "design",
        "Design",
        "Your role in this chat is design: propose and build the interface, show it with the artifact tool and keep to the project's design system.",
    ),
    (
        "image",
        "Image generation",
        "Your role in this chat is image generation: make the images asked for, show each one with the artifact tool (svg or html) and say what it shows.",
    ),
];

/// The role id for an id or a UI name ("Coding", "image generation"); `None` for no role ("", "auto") and for a name
/// that is not a preset.
pub fn role_id(s: &str) -> Option<&'static str> {
    let s = s.trim();
    ROLES
        .iter()
        .find(|(id, name, _)| id.eq_ignore_ascii_case(s) || name.eq_ignore_ascii_case(s))
        .map(|(id, _, _)| *id)
}

/// The brief of a role preset, by id or name.
pub fn role_brief(role: &str) -> Option<&'static str> {
    let id = role_id(role)?;
    ROLES.iter().find(|r| r.0 == id).map(|r| r.2)
}

/// What a Pilot of each role is held to when its profile leaves it unset: what done means, the most words in a channel
/// reply, and whether each claim cites its source.
pub const ROLE_DEFAULTS: [(&str, &str, u32, bool); 7] = [
    ("lead", "one answer to the person; every part you handed off came back with its done-when met, or is named as not met.", 120, false),
    ("coding", "the project's checks ran green after your last change, and your last message lists what you did not verify.", 80, false),
    ("review", "PASS, or each finding with its file:line and a failing case.", 120, false),
    ("research", "every claim carries a link or a memory citation, and you name what you could not find.", 120, true),
    ("watch", "you post only when a watched value crosses its threshold, and each post links the source with the old and new value.", 40, true),
    ("design", "the artifact renders and was looked at (a screenshot or the artifact page).", 80, false),
    ("image", "the artifact renders and was looked at (a screenshot or the artifact page).", 80, false),
];

/// The defaults of a role preset, by id or name: done-when, reply words, cite.
pub fn role_defaults(role: &str) -> Option<(&'static str, u32, bool)> {
    let id = role_id(role)?;
    ROLE_DEFAULTS
        .iter()
        .find(|r| r.0 == id)
        .map(|r| (r.1, r.2, r.3))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Unattributed {
    /// The agent has no recorded origin.
    NoOrigin,
    /// The agent, its adder or its owner is not a member of the chat (or is not a person where one is required).
    UnknownMember,
    /// Agents added each other in a loop, so no person is at the end of the chain.
    Cycle,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "state", rename_all = "snake_case")]
pub enum Attribution {
    /// Bill this person (member id).
    Person {
        id: String,
    },
    Unattributed {
        why: Unattributed,
    },
}

impl Attribution {
    /// The person billed, or `None` when unattributed.
    pub fn person(&self) -> Option<&str> {
        match self {
            Attribution::Person { id } => Some(id),
            Attribution::Unattributed { .. } => None,
        }
    }
}

/// Who is billed for `member_id`'s usage in a chat with these members. Pure.
pub fn billing_owner(members: &[ChatMember], member_id: &str) -> Attribution {
    let find = |id: &str| members.iter().find(|m| m.id == id);
    let unknown = Attribution::Unattributed {
        why: Unattributed::UnknownMember,
    };
    let mut cur = match find(member_id) {
        Some(m) => m,
        None => return unknown,
    };
    // Each hop moves to a different member, so more hops than members means a loop.
    for _ in 0..=members.len() {
        if cur.kind == MemberKind::Person {
            return Attribution::Person { id: cur.id.clone() };
        }
        cur = match &cur.origin {
            None => {
                return Attribution::Unattributed {
                    why: Unattributed::NoOrigin,
                }
            }
            Some(AgentOrigin::LocalOf { owner }) => match find(owner) {
                Some(p) if p.kind == MemberKind::Person => {
                    return Attribution::Person { id: p.id.clone() }
                }
                _ => return unknown,
            },
            Some(AgentOrigin::AddedBy { by }) => match find(by) {
                Some(m) => m,
                None => return unknown,
            },
        };
    }
    Attribution::Unattributed {
        why: Unattributed::Cycle,
    }
}

/// Attribution of every agent member, in member order.
pub fn attributions(members: &[ChatMember]) -> Vec<(String, Attribution)> {
    members
        .iter()
        .filter(|m| m.kind == MemberKind::Agent)
        .map(|m| (m.id.clone(), billing_owner(members, &m.id)))
        .collect()
}

/// Wire shape of one chat message. Transport is a later slice; nothing here sends or receives.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Envelope {
    /// Envelope version, 1.
    pub v: u32,
    /// Unique per message, chosen by the sender.
    pub id: String,
    pub chat_id: String,
    /// Member id of the sender (a person, or an agent speaking for itself).
    pub from: String,
    /// Unix milliseconds, sender's clock.
    pub sent_at: i64,
    #[serde(default)]
    pub reply_to: Option<String>,
    pub body: EnvelopeBody,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum EnvelopeBody {
    /// Chat text. `mentions` are member ids the sender addressed with @.
    Text {
        text: String,
        #[serde(default)]
        mentions: Vec<String>,
    },
    /// A member joined; for agents `member.origin` carries who added it (the attribution input).
    Join {
        member: ChatMember,
    },
    Leave {
        member_id: String,
    },
    /// One normalized event from an agent member's run.
    Agent {
        event: AgentEvent,
    },
}

#[cfg(test)]
mod tests {
    use super::*;
    use AgentOrigin::*;

    fn chat() -> Vec<ChatMember> {
        vec![
            ChatMember::person("alex", "Alex"),
            ChatMember::person("ana", "Ana"),
            ChatMember::agent(
                "claude",
                "Claude Code",
                "claude",
                AddedBy { by: "alex".into() },
            ),
            ChatMember::agent(
                "codex",
                "Codex",
                "codex",
                LocalOf {
                    owner: "ana".into(),
                },
            ),
        ]
    }
    fn who(m: &[ChatMember], id: &str) -> Option<String> {
        billing_owner(m, id).person().map(String::from)
    }

    #[test]
    fn agent_added_by_a_bills_a() {
        assert_eq!(who(&chat(), "claude").as_deref(), Some("alex"));
    }

    #[test]
    fn local_agent_bills_its_owner_even_when_someone_else_added_it() {
        // Alex dragged Ana's local Codex in; Ana still pays for it. Only the origin decides.
        let mut m = chat();
        m.push(ChatMember::agent(
            "codex2",
            "Codex",
            "codex",
            LocalOf {
                owner: "ana".into(),
            },
        ));
        assert_eq!(who(&m, "codex").as_deref(), Some("ana"));
        assert_eq!(who(&m, "codex2").as_deref(), Some("ana"));
    }

    #[test]
    fn people_bill_themselves() {
        assert_eq!(who(&chat(), "ana").as_deref(), Some("ana"));
    }

    #[test]
    fn agent_added_by_an_agent_follows_the_chain() {
        let mut m = chat();
        m.push(ChatMember::agent(
            "gemini",
            "Gemini",
            "gemini",
            AddedBy {
                by: "claude".into(),
            },
        ));
        assert_eq!(who(&m, "gemini").as_deref(), Some("alex"));
        m.push(ChatMember::agent(
            "grok",
            "Grok Build",
            "grok",
            AddedBy { by: "codex".into() },
        ));
        assert_eq!(who(&m, "grok").as_deref(), Some("ana"));
    }

    #[test]
    fn fails_closed() {
        let mut m = chat();
        m.push(ChatMember {
            origin: None,
            ..ChatMember::agent("x", "X", "claude", AddedBy { by: "alex".into() })
        });
        m.push(ChatMember::agent(
            "ghost",
            "Ghost",
            "claude",
            AddedBy {
                by: "nobody".into(),
            },
        ));
        m.push(ChatMember::agent(
            "orphan",
            "Orphan",
            "claude",
            LocalOf {
                owner: "claude".into(),
            },
        ));
        assert_eq!(
            billing_owner(&m, "x"),
            Attribution::Unattributed {
                why: Unattributed::NoOrigin
            }
        );
        assert_eq!(
            billing_owner(&m, "ghost"),
            Attribution::Unattributed {
                why: Unattributed::UnknownMember
            }
        );
        // A local agent whose "owner" is an agent is not a person's own agent.
        assert_eq!(
            billing_owner(&m, "orphan"),
            Attribution::Unattributed {
                why: Unattributed::UnknownMember
            }
        );
        assert_eq!(
            billing_owner(&m, "missing"),
            Attribution::Unattributed {
                why: Unattributed::UnknownMember
            }
        );
    }

    #[test]
    fn agent_loops_are_unattributed() {
        let m = vec![
            ChatMember::agent("a", "A", "claude", AddedBy { by: "b".into() }),
            ChatMember::agent("b", "B", "codex", AddedBy { by: "a".into() }),
        ];
        assert_eq!(
            billing_owner(&m, "a"),
            Attribution::Unattributed {
                why: Unattributed::Cycle
            }
        );
        let selfish = vec![ChatMember::agent(
            "a",
            "A",
            "claude",
            AddedBy { by: "a".into() },
        )];
        assert_eq!(
            billing_owner(&selfish, "a"),
            Attribution::Unattributed {
                why: Unattributed::Cycle
            }
        );
    }

    #[test]
    fn attributions_lists_agents_only_in_member_order() {
        let a = attributions(&chat());
        assert_eq!(
            a.iter().map(|(id, _)| id.as_str()).collect::<Vec<_>>(),
            ["claude", "codex"]
        );
        assert_eq!(a[0].1, Attribution::Person { id: "alex".into() });
        assert_eq!(a[1].1, Attribution::Person { id: "ana".into() });
    }

    #[test]
    fn envelope_round_trips_and_has_a_stable_shape() {
        let e = Envelope {
            v: 1,
            id: "m1".into(),
            chat_id: "c1".into(),
            from: "alex".into(),
            sent_at: 1_792_600_000_000,
            reply_to: None,
            body: EnvelopeBody::Join {
                member: chat().remove(2),
            },
        };
        let j = serde_json::to_value(&e).unwrap();
        assert_eq!(j["body"]["kind"], "join");
        assert_eq!(j["body"]["member"]["origin"]["how"], "added_by");
        assert_eq!(j["body"]["member"]["origin"]["by"], "alex");
        assert_eq!(serde_json::from_value::<Envelope>(j).unwrap(), e);
        let t: Envelope = crate::json_from_str(
            r#"{"v":1,"id":"m2","chat_id":"c1","from":"ana","sent_at":5,"body":{"kind":"text","text":"hi @Codex"}}"#,
        )
        .unwrap();
        assert_eq!(
            t.body,
            EnvelopeBody::Text {
                text: "hi @Codex".into(),
                mentions: vec![]
            }
        );
        assert_eq!(t.reply_to, None);
    }

    #[test]
    fn roles_are_seven_presets_named_by_id_or_label_each_with_its_defaults() {
        let ids: Vec<&str> = ROLES.iter().map(|r| r.0).collect();
        // Pilots (AGENT-SYSTEM 2.2) add watch to the six chat presets.
        assert_eq!(
            ids,
            ["lead", "coding", "review", "research", "watch", "design", "image"]
        );
        let with_defaults: Vec<&str> = ROLE_DEFAULTS.iter().map(|r| r.0).collect();
        assert_eq!(
            with_defaults, ids,
            "every preset has its defaults, in order"
        );
        assert_eq!(role_id("Watch"), Some("watch"));
        assert!(role_brief("watch").unwrap().contains("threshold"));
        assert_eq!(role_defaults("Research").unwrap().1, 120);
        assert!(role_defaults("research").unwrap().2, "research cites");
        assert_eq!(role_defaults("watch").unwrap().1, 40);
        assert!(role_defaults("coding")
            .unwrap()
            .0
            .contains("checks ran green"));
        assert_eq!(role_defaults("pirate"), None);
        for (_, done, _, _) in ROLE_DEFAULTS {
            assert!(done.len() < 160 && !done.contains('\u{b7}'), "{done}");
        }
        assert_eq!(role_id("Image generation"), Some("image"));
        assert_eq!(role_id(" coding "), Some("coding"));
        assert_eq!(role_id("Lead"), Some("lead"));
        for none in ["", "Auto", "auto", "pirate"] {
            assert_eq!(role_id(none), None, "{none}");
        }
        assert!(role_brief("review").unwrap().contains("review"));
        // Every brief is one short paragraph with no middle dot (crates/seq-guards/tests/no_middle_dot.rs).
        for (_, _, brief) in ROLES {
            assert!(brief.len() < 240 && !brief.contains('\u{b7}'), "{brief}");
        }
        // A member without a role keeps the JSON shape it always had; with one it carries `role`.
        let m = ChatMember::agent("codex", "Codex", "codex", AddedBy { by: "me".into() });
        assert!(serde_json::to_value(&m).unwrap().get("role").is_none());
        let r = ChatMember {
            role: Some("review".into()),
            ..m
        };
        assert_eq!(serde_json::to_value(&r).unwrap()["role"], "review");
    }
}
