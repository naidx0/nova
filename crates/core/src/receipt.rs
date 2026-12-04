//! A per-run receipt (T3 Code): what a turn was allowed to do and what it did, summed from its
//! run log. The log keeps a call's label and target, not the connector it ran through, so connector
//! calls are judged against a default connector and a tool the record does not name counts as
//! `write`, the fail-closed side. Approval prompts and their answers are logged (`Kind::Ask`,
//! `Kind::Answer`); a log written before that has none, so those runs show 0.
use crate::connectors::{self, Connector, Scope};
use crate::runlog::{Kind, Record};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The receipt of one run: the same records always give the same bytes.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Receipt {
    /// Tool calls by the name the record carried.
    pub tool_calls: BTreeMap<String, u64>,
    /// Connector calls by the scope they needed.
    pub scopes: ScopeCounts,
    /// Approval prompts raised (`Kind::Ask`). A run logged before asks were kept shows 0.
    pub asks: u64,
    /// Prompts answered Allow or Always allow.
    pub allowed: u64,
    /// Prompts denied.
    pub denied: u64,
    /// Provider switches mid-run (usage limit, full context, model change).
    pub provider_switches: u64,
    /// Paths write steps named, in order, each once.
    pub files_written: Vec<String>,
    /// Who asked for the run, when the log's user record names them (a teammate's prompt carries its
    /// member id, ticket t6); the person's own prompt, or a log from before askers were kept, shows `None`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub asked_by: Option<String>,
    /// The hash of each policy that governed the run (`Kind::Policy`), in order, each once: one unless it changed.
    /// A run logged before policies were kept shows none.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub policies: Vec<String>,
}

/// Connector calls by the scope they needed, in `Scope` order.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScopeCounts {
    pub read: u64,
    pub draft: u64,
    pub write: u64,
    pub send: u64,
}

/// Sum `records` (a thread's run log) into its receipt.
pub fn from_records(records: &[Record]) -> Receipt {
    let connector = default_connector();
    let mut receipt = Receipt::default();
    for rec in records {
        match rec.kind {
            Kind::ToolCall => {
                *receipt.tool_calls.entry(rec.name.clone()).or_default() += 1;
                if let Some(tool) = connector_tool(&rec.name) {
                    receipt
                        .scopes
                        .add(connectors::scope_of(&connector, &tool, None));
                }
                if writes_file(&rec.name)
                    && !rec.text.is_empty()
                    && !receipt.files_written.contains(&rec.text)
                {
                    receipt.files_written.push(rec.text.clone());
                }
            }
            Kind::Ask => receipt.asks += 1,
            Kind::Answer if rec.text == "deny" => receipt.denied += 1,
            Kind::Answer => receipt.allowed += 1,
            Kind::ProviderSwitch => receipt.provider_switches += 1,
            Kind::Policy if !receipt.policies.contains(&rec.id) => {
                receipt.policies.push(rec.id.clone());
            }
            Kind::User if rec.from.is_some() => {
                receipt.asked_by = rec.from.clone();
            }
            _ => {}
        }
    }
    receipt
}

impl ScopeCounts {
    fn add(&mut self, scope: Scope) {
        match scope {
            Scope::Read => self.read += 1,
            Scope::Draft => self.draft += 1,
            Scope::Write => self.write += 1,
            Scope::Send => self.send += 1,
        }
    }
}

/// The connector every record is judged against: no scope table, no hints, no plugin scopes, so a
/// tool the record does not name is `write` (fail closed, rule 5).
fn default_connector() -> Connector {
    connectors::validate(
        &connectors::Draft {
            name: "receipt".into(),
            kind: connectors::Kind::Stdio,
            command: "receipt".into(),
            ..Default::default()
        },
        &[],
        &[],
    )
    .expect("a fixed draft validates")
}

/// The tool name a connector call's label still carries, when it does: `mcp__seqc_<server>__<tool>`
/// and "Used <tool> in seqc_<server>" keep it; a verb label like "Sent email in Seqc Gmail" lost it,
/// so the label itself is judged and `scope_of` does not know it: write.
fn connector_tool(name: &str) -> Option<String> {
    if let Some(rest) = name.strip_prefix("mcp__seqc_") {
        return rest
            .rsplit("__")
            .next()
            .filter(|t| !t.is_empty())
            .map(str::to_string);
    }
    if let Some((tool, server)) = name
        .strip_prefix("Used ")
        .and_then(|rest| rest.rsplit_once(" in "))
    {
        if server.starts_with(connectors::SERVER_PREFIX) {
            return Some(tool.to_string());
        }
    }
    if name
        .rsplit_once(" in ")
        .is_some_and(|(_, s)| s == "Seqc" || s.starts_with("Seqc "))
    {
        return Some(name.to_string());
    }
    None
}

/// Whether a call's name is a file-write step: the edit tools' raw names, and the verb labels the
/// drivers give the same steps (`tool_step`'s "Edited" / "Wrote").
fn writes_file(name: &str) -> bool {
    crate::approval::is_edit_tool(name) || matches!(name, "Edited" | "Wrote")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::event::{AgentEvent, StepKind, StepStatus};
    use crate::runlog;

    /// A `tool_call` record the way `runlog::from_event` keeps a running step: `name` is the step's
    /// label, `text` its target.
    fn call(provider: &str, label: &str, target: &str) -> Record {
        runlog::from_event(
            provider,
            &AgentEvent::Step {
                place: None,
                kind: StepKind::Tool,
                label: label.into(),
                target: target.into(),
                status: StepStatus::Running,
                id: None,
                detail: None,
                added: None,
                removed: None,
                patch: None,
                exit_code: None,
                output_hash: None,
                duration_ms: None,
                output: None,
                output_bytes: None,
                tool: None,
            },
        )
        .expect("a running step is a tool call")
    }

    #[test]
    fn a_receipt_counts_tools_by_name_and_scope() {
        let records = [
            call("claude", "Wrote", "src/a.rs"),
            call("claude", "Ran", "cargo test"),
            call("claude", "Wrote", "src/b.rs"),
            call("claude", "Used send_email in seqc_gmail", ""),
            call("claude", "Used read_email in seqc_gmail", ""),
        ];
        let r = from_records(&records);
        assert_eq!(
            r.tool_calls,
            BTreeMap::from([
                ("Wrote".to_string(), 2),
                ("Ran".to_string(), 1),
                ("Used send_email in seqc_gmail".to_string(), 1),
                ("Used read_email in seqc_gmail".to_string(), 1),
            ])
        );
        assert_eq!(r.scopes.send, 1);
        // `read_email` is not in the log's record of the connector's table: write, fail closed.
        assert_eq!(r.scopes.write, 1);
        assert_eq!((r.scopes.read, r.scopes.draft), (0, 0));
        assert_eq!(r.files_written, ["src/a.rs", "src/b.rs"]);
    }

    /// Two different tools never read as the Web search connector's call: Nova's own browser reading a page ("Read the
    /// page"), Claude's search ("Searched the web for", kind `Web`) and an ACP agent's tool titled "Read the page" are no
    /// connector call in the receipt or in the chat's check. Control: the connector's own step, by its label, is one.
    #[test]
    fn a_step_that_only_reads_like_web_search_is_not_the_connectors() {
        let connector = [
            "Used firecrawl search in Seqc Web Search",
            "Used firecrawl_search in seqc_web_search",
        ];
        let records = [
            call("claude", "Read the page", ""),
            call("claude", "Searched the web for", "release notes"),
            call("acp", "Read the page", ""),
            call("claude", connector[0], "release notes"),
        ];
        let r = from_records(&records);
        let s = r.scopes;
        assert_eq!(s.read + s.draft + s.write + s.send, 1, "{s:?}");
        assert!(!connectors::web_search_step(
            StepKind::Tool,
            "Read the page"
        ));
        assert!(!connectors::web_search_step(
            StepKind::Web,
            "Searched the web for"
        ));
        assert!(!connectors::web_search_step(
            StepKind::Tool,
            "Searched the web for"
        ));
        for label in connector {
            assert!(
                connectors::web_search_step(StepKind::Tool, label),
                "{label}"
            );
        }
    }

    /// Slice 8: the receipt names each policy that governed the run, in order and once; a log with none has none,
    /// and the field is then left out of the bytes.
    #[test]
    fn the_receipt_names_each_policy_that_governed_the_run_once() {
        let (hub, _asks) = crate::approval::ApprovalHub::new(crate::approval::Mode::Ask);
        let at = |mode| {
            hub.set_run_mode("r", mode);
            runlog::policy_record("claude", &hub.effective_policy("r").unwrap())
        };
        use crate::approval::Mode::{Ask, Auto};
        let (ask, auto, again) = (at(Ask), at(Auto), at(Ask));
        assert_eq!(
            (ask.kind, ask.id.len(), &ask.id),
            (Kind::Policy, 64, &again.id)
        );
        assert!(ask.text.contains(r#""mode":"ask""#), "{}", ask.text);
        let r = from_records(&[
            ask.clone(),
            call("claude", "Read", "a.rs"),
            auto.clone(),
            again,
        ]);
        assert_eq!(r.policies, vec![ask.id, auto.id]);
        let none = crate::json_to_string(&from_records(&[call("claude", "Read", "a.rs")])).unwrap();
        assert!(!none.contains("policies"), "{none}");
    }

    #[test]
    fn an_empty_thread_has_an_empty_receipt() {
        assert_eq!(from_records(&[]), Receipt::default());
    }

    #[test]
    fn an_unknown_tool_counts_as_write() {
        // A raw `mcp__seqc_<server>__<tool>` name and a verb label that lost the tool name
        // ("Sent email in Seqc Gmail") are both connector tools the record cannot scope: write.
        let r = from_records(&[
            call("claude", "mcp__seqc_acme__obliterate_everything", ""),
            call("claude", "Sent email in Seqc Gmail", ""),
        ]);
        assert_eq!(r.scopes.write, 2);
        assert_eq!((r.scopes.read, r.scopes.draft, r.scopes.send), (0, 0, 0));
    }

    #[test]
    fn the_same_records_give_the_same_receipt_bytes() {
        let records = [
            call("claude", "Wrote", "a.rs"),
            call("codex", "Used send_email in seqc_gmail", ""),
            runlog::switch_record("claude", "codex", runlog::ContinueWhy::Usage),
        ];
        let a = crate::json_to_vec(&from_records(&records)).unwrap();
        let b = crate::json_to_vec(&from_records(&records)).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn a_provider_switch_is_counted() {
        let r = from_records(&[
            runlog::switch_record("claude", "codex", runlog::ContinueWhy::Usage),
            runlog::switch_record("codex", "claude", runlog::ContinueWhy::Model),
        ]);
        assert_eq!(r.provider_switches, 2);
    }

    fn approval(id: &str, tool: &str) -> Record {
        runlog::from_event(
            "claude",
            &AgentEvent::Approval {
                id: id.into(),
                label: format!("Run {tool}"),
                tool: tool.into(),
                input: serde_json::Value::Null,
            },
        )
        .expect("an approval prompt is logged")
    }

    fn answer(id: &str, decision: crate::approval::Decision) -> Record {
        runlog::from_event(
            "claude",
            &AgentEvent::ApprovalResolved {
                id: id.into(),
                decision,
            },
        )
        .expect("an answer is logged")
    }

    #[test]
    fn asks_allowed_and_denied_are_counted_from_the_log() {
        use crate::approval::Decision::*;
        let r = from_records(&[
            approval("a", "Bash"),
            answer("a", Allow),
            approval("b", "Write"),
            answer("b", Deny),
            approval("c", "Bash"),
            answer("c", AllowAlways),
        ]);
        assert_eq!((r.asks, r.allowed, r.denied), (3, 2, 1));
    }

    #[test]
    fn a_run_with_no_prompts_shows_zero_asks() {
        let r = from_records(&[call("claude", "Wrote", "a.rs")]);
        assert_eq!((r.asks, r.allowed, r.denied), (0, 0, 0));
    }

    #[test]
    fn the_receipt_names_who_asked_when_the_user_record_does() {
        let r = from_records(&[
            runlog::user_record_by("claude", "write the doc", Some("ana")),
            call("claude", "Wrote", "a.rs"),
        ]);
        assert_eq!(r.asked_by.as_deref(), Some("ana"));
        // A log written before askers were kept, or the person's own prompt, shows none.
        let r = from_records(&[runlog::user_record("claude", "hi")]);
        assert_eq!(r.asked_by, None);
        // The newest asker wins on a thread that held more than one prompt.
        let r = from_records(&[
            runlog::user_record_by("claude", "one", Some("ana")),
            runlog::user_record_by("claude", "two", Some("bo")),
        ]);
        assert_eq!(r.asked_by.as_deref(), Some("bo"));
    }

    #[test]
    fn an_ask_keeps_its_tool_and_an_answer_its_id() {
        let ask = approval("x1", "Bash");
        assert_eq!(
            (ask.kind, ask.id.as_str(), ask.name.as_str()),
            (Kind::Ask, "x1", "Bash")
        );
        let a = answer("x1", crate::approval::Decision::Deny);
        assert_eq!(
            (a.kind, a.id.as_str(), a.text.as_str()),
            (Kind::Answer, "x1", "deny")
        );
    }
}
