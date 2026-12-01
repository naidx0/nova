//! Slash commands typed in the composer (docs/redesign/GAPS.md 2.1): one registry ([`COMMANDS`]) and one parser
//! ([`parse`]), so every later command is listed, parsed and refused the same way. The first is `/btw`: a side question
//! answered in a side thread while the running turn continues ([`Store::turn_aside`]).
use crate::chatapi::ApiError;
use crate::store::Store;
use serde::Serialize;

/// A parsed command, ready to run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "command", rename_all = "snake_case")]
pub enum Slash {
    Btw { prompt: String },
}

/// One registered command: its name (typed after "/"), what its argument is, a short line for the composer's menu, and
/// how its argument becomes a [`Slash`].
pub struct SlashCommand {
    pub name: &'static str,
    pub args: &'static str,
    pub summary: &'static str,
    build: fn(&str) -> Result<Slash, ApiError>,
}

pub const COMMANDS: &[SlashCommand] = &[SlashCommand {
    name: "btw",
    args: "question",
    summary: "Ask on the side while the turn keeps going",
    build: |arg| match arg {
        "" => Err(ApiError::invalid("Write the question after /btw.")),
        q => Ok(Slash::Btw { prompt: q.into() }),
    },
}];

/// Composer text as a command: `None` when it is not a registered one, so "/usr/bin" or "/later" is sent as written.
pub fn parse(text: &str) -> Option<Result<Slash, ApiError>> {
    let rest = text.trim_start().strip_prefix('/')?;
    let (name, arg) = rest
        .split_once(char::is_whitespace)
        .map_or((rest, ""), |(n, a)| (n, a.trim()));
    let cmd = COMMANDS
        .iter()
        .find(|c| c.name.eq_ignore_ascii_case(name))?;
    Some((cmd.build)(arg))
}

/// A side question, ready for the shell to run as a side thread of `parent`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Aside {
    pub side_thread_id: i64,
    pub parent: i64,
    /// The agent and model the parent's last turn ran (its agent when it has not run yet).
    pub agent: String,
    pub model: Option<String>,
    /// What the side agent is asked: the conversation so far, then the question.
    pub prompt: String,
    /// The side thread only reads: it answers, it does not act.
    pub readonly: bool,
}

/// How many of the parent's newest messages the side question carries, and how much of each.
const CONTEXT_MESSAGES: usize = 12;
const CONTEXT_CHARS: usize = 600;

impl Store {
    /// `/btw`: a side thread of `thread_id` holding the question, and the prompt that answers it from the conversation so
    /// far. The running turn is not touched; the side thread is one of the turn's replies (`thread_replies_summary`).
    pub fn turn_aside(&self, thread_id: i64, prompt: &str) -> Result<Aside, ApiError> {
        let parent = self
            .thread(thread_id)?
            .ok_or_else(|| ApiError::not_found(format!("There is no thread {thread_id}.")))?;
        let question = prompt.trim();
        if question.is_empty() || question.chars().count() > 20_000 {
            return Err(ApiError::invalid(
                "Write the question in 1 to 20000 characters.",
            ));
        }
        let said = self.said(thread_id, 0, true)?;
        let lines: Vec<String> = said[said.len().saturating_sub(CONTEXT_MESSAGES)..]
            .iter()
            .map(|s| {
                let who = if s.person {
                    "person"
                } else {
                    s.author.as_deref().unwrap_or("agent")
                };
                let text: String = s.text.chars().take(CONTEXT_CHARS).collect();
                format!("{who}: {}", text.trim())
            })
            .collect();
        let side = self.create_thread_as(
            &crate::team::title_of(question),
            &parent.agent,
            Some(thread_id),
            "chat",
            parent.project.as_deref(),
        )?;
        self.add_message(side, "user", "text", question)?;
        self.add_message(
            side,
            "agent",
            "aside",
            &serde_json::json!({ "type": "aside", "parent": thread_id }).to_string(),
        )?;
        let (agent, model) = self
            .last_turn_identity(thread_id)
            .map_or((parent.agent.clone(), None), |(a, m)| {
                (a, Some(m).filter(|m| !m.is_empty()))
            });
        Ok(Aside {
            side_thread_id: side,
            parent: thread_id,
            agent,
            model,
            prompt: format!(
                "A side question about a conversation that is still running. Answer it briefly from what is below; do not \
                 change anything.\n\n<conversation>\n{}\n</conversation>\n\nQuestion: {question}",
                lines.join("\n")
            ),
            readonly: true,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_parser_knows_only_registered_commands() {
        assert_eq!(
            parse("  /btw  what does Linear charge? ").unwrap().unwrap(),
            Slash::Btw {
                prompt: "what does Linear charge?".into()
            }
        );
        assert_eq!(
            parse("/BTW\tsame?").unwrap().unwrap(),
            Slash::Btw {
                prompt: "same?".into()
            }
        );
        assert_eq!(parse("/btw").unwrap().unwrap_err().code, "invalid");
        assert_eq!(parse("/btw   ").unwrap().unwrap_err().code, "invalid");
        for plain in [
            "/usr/bin/env",
            "/later do it",
            "hello /btw x",
            "",
            "btw x",
            "/",
        ] {
            assert!(parse(plain).is_none(), "{plain}");
        }
        let names: Vec<&str> = COMMANDS.iter().map(|c| c.name).collect();
        assert_eq!(names, ["btw"]);
        for c in COMMANDS {
            assert!(
                parse(&format!("/{} x", c.name)).unwrap().is_ok(),
                "{} parses",
                c.name
            );
        }
    }

    #[test]
    fn btw_opens_a_side_thread_and_leaves_the_running_turn_alone() {
        let s = Store::memory_db().unwrap();
        let t = s.create_thread("nova-pricing", "claude", None).unwrap();
        s.add_message(t, "user", "text", "Build the pricing editor")
            .unwrap();
        let said = s
            .add_message(t, "agent", "text", "Sending Composer 2 for the build.")
            .unwrap();
        s.set_status(t, "running").unwrap();
        s.remember_turn_identity(t, "cursor", "composer-2");

        let a = s
            .turn_aside(t, "  What did Notion charge again?  ")
            .unwrap();
        assert_eq!(
            (a.parent, a.agent.as_str(), a.model.as_deref(), a.readonly),
            (t, "cursor", Some("composer-2"), true)
        );
        assert!(
            a.prompt.contains(
                "person: Build the pricing editor\nagent: Sending Composer 2 for the build."
            ),
            "{}",
            a.prompt
        );
        assert!(a
            .prompt
            .ends_with("Question: What did Notion charge again?"));
        let side = s.thread(a.side_thread_id).unwrap().unwrap();
        assert_eq!(
            (side.parent_id, side.title.as_str()),
            (Some(t), "What did Notion charge again?")
        );
        let first = &s.messages(a.side_thread_id, 0, 10).unwrap()[0];
        assert_eq!(
            (first.role.as_str(), first.body.as_str()),
            ("user", "What did Notion charge again?")
        );
        assert_eq!(
            s.thread(t).unwrap().unwrap().status,
            "running",
            "the turn keeps going"
        );
        assert_eq!(
            s.thread_replies_summary(&[said]).unwrap()[0].thread_ids,
            [a.side_thread_id]
        );

        assert_eq!(s.turn_aside(t, " ").unwrap_err().code, "invalid");
        assert_eq!(s.turn_aside(4242, "x").unwrap_err().code, "not_found");
    }
}
