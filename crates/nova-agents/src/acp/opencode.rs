//! OpenCode 2.7 reports only the selected model's efforts in session/configOptions.
use super::{
    CallState, Choices, Desk, Event, ModelInfo, Rights, Speaks, Spent, Tool, Value, Why, describe, json, list, merge,
    text, words,
};
use std::collections::HashMap;

#[derive(Clone, Default)]
struct Levels {
    efforts: Vec<String>,
    usual: Option<String>,
}

#[derive(Default)]
pub(super) struct Catalog {
    first: String,
    learned: HashMap<String, Levels>,
}

impl Catalog {
    pub(super) fn with(mut self, choices: &Choices) -> Self {
        let Some(now) = choices.now() else { return self };
        if self.first.is_empty() {
            self.first = now.into();
        }
        let model = self.learned.entry(now.into()).or_default();
        model.efforts = Choices::values(choices.effort.as_ref()).into_iter().map(|(id, _)| id.into()).collect();
        // The effort that came with the model is its default. A later choice belongs to this talk.
        if !model.usual.as_ref().is_some_and(|level| model.efforts.contains(level)) {
            model.usual = choices.effort.as_ref().and_then(|it| it["currentValue"].as_str()).map(Into::into);
        }
        self
    }

    pub(super) fn efforts(&self, model: &str) -> Vec<String> {
        self.learned.get(model).map(|it| it.efforts.clone()).unwrap_or_default()
    }

    pub(super) fn models(&self, mut names: Vec<(&str, &str)>) -> Vec<ModelInfo> {
        if let Some(at) = names.iter().position(|(id, _)| *id == self.first) {
            names[..=at].rotate_right(1);
        }
        names
            .into_iter()
            .map(|(id, label)| {
                let Levels { efforts, usual } = self.learned.get(id).cloned().unwrap_or_default();
                ModelInfo { id: id.into(), label: label.into(), efforts, usual, is: None }
            })
            .collect()
    }
}

/// What it reads as the last of its settings, for one start: https://opencode.ai/v1/docs/config/, and in 2.7.0
/// packages/core/src/config.ts. No file of the person is touched.
const CONTENT: &str = "OPENCODE_CONFIG_CONTENT";

/// An agent of ours in what it is given. It names its agents when it opens a talk, and this one is there only when it took all.
const PROOF: &str = "nova-rules";

/// What its environment gets, so that it asks as these rights say. None when that holds something that nobody can add to.
pub(super) fn given(rights: Rights) -> Option<Vec<(&'static str, String)>> {
    let there = match std::env::var(CONTENT) {
        Ok(text) => text,
        Err(std::env::VarError::NotPresent) => String::new(),
        Err(_) => return None,
    };
    Some(vec![(CONTENT, rules(rights, &there)?)])
}

/// The last rule that matches counts, so ours stand behind those of the person, for all agents and for each that it brings:
/// their own rules come after those for all. Nothing is ever allowed here. An agent of the person or an "always" of theirs
/// could still allow it, and for these the policy asks each time. https://opencode.ai/docs/permissions/ and
/// packages/core/src/permission.ts at anomalyco/opencode v2.7.0.
fn rules(rights: Rights, there: &str) -> Option<String> {
    let mut all: Value = if there.trim().is_empty() { json!({}) } else { serde_json::from_str(there).ok()? };
    // Its older form is read in another way.
    let old = ["permission", "agent", "mode"].iter().any(|it| all.get(it).is_some());
    if !all.is_object() || old {
        return None;
    }
    let asks = |action: &str| json!({"action": action, "resource": "*", "effect": "ask"});
    let outside = [asks("shell"), asks("external_directory")];
    let mut actions = vec!["shell", "external_directory"];
    adds(&mut all["permissions"], &outside)?;
    for agent in ["build", "general", "explore"] {
        let to = object(object(&mut all["agents"])?.entry(agent).or_insert(Value::Null))?;
        let to = to.entry("permissions").or_insert(Value::Null);
        adds(to, &outside)?;
        // Those that only read are denied it by their own rules, and that stays.
        if rights == Rights::Asks && agent != "explore" {
            adds(to, &[asks("edit")])?;
        }
    }
    if rights == Rights::Asks {
        actions.push("edit");
    }
    let each = actions
        .iter()
        .map(|it| json!({"action": "experimental.tool.auto", "resource": format!("{it}:*"), "effect": "deny"}));
    adds(&mut all["policies"], &each.collect::<Vec<_>>())?;
    all["agents"][PROOF] = json!({"description": "Asks as Nova was told", "mode": "primary"});
    Some(all.to_string())
}

fn object(it: &mut Value) -> Option<&mut serde_json::Map<String, Value>> {
    if it.is_null() {
        *it = json!({});
    }
    it.as_object_mut()
}

fn adds(to: &mut Value, more: &[Value]) -> Option<()> {
    if to.is_null() {
        *to = json!([]);
    }
    to.as_array_mut()?.extend_from_slice(more);
    Some(())
}

/// Whether what it opened shows that it has the rules.
pub(super) fn took(choices: &Choices) -> bool {
    Choices::values(choices.mode.as_ref()).iter().any(|it| it.0 == PROOF)
}

/// Whether all of them count in this version. An older one leaves out what it does not know, and says nothing of it.
pub(super) fn knows_rules(hello: &Value) -> bool {
    super::since(text(&hello["agentInfo"]["version"]), [2, 7, 0])
}

/// The list command reports only connected integrations. No connections need not prevent a free model from working.
pub(super) fn connected(said: &str) -> Option<bool> {
    let result: Value = serde_json::from_str(said).ok()?;
    let connected = |it: &Value| {
        !text(&it["id"]).is_empty() && list(&it["connections"]).iter().any(|entry| !text(&entry["type"]).is_empty())
    };
    list(&result).iter().any(connected).then_some(true)
}

/// Only a confirmed idle session lets Nova send these words in a new turn.
pub(super) fn receipt(result: &Value) -> Option<bool> {
    match result["outcome"].as_str()? {
        "injected" => Some(true),
        "promptRequired" if result["reason"] == "noRunningTurn" => Some(false),
        _ => None,
    }
}

/// Whether a limit that it met is none of those that pass by themselves. Its quota can be that of a plan or of an account that
/// pays by use, and it does not say which.
pub(super) fn pays(error: &Value, words: &str) -> bool {
    let limit = matches!(failure(error, String::new(), 0), Why::Limit { .. });
    let passes = match text(&error["data"]["errorName"]) {
        "provider.rate-limit" | "provider.free-limit" => true,
        "provider.quota" => false,
        _ => error["code"] != -32003 && crate::limits::is_everyday(words),
    };
    limit && !passes
}

pub(super) fn failure(error: &Value, words: String, now: i64) -> Why {
    let data = &error["data"];
    let status = data["status"].as_u64();
    if error["code"] == -32003
        || status == Some(429)
        || matches!(text(&data["errorName"]), "provider.quota" | "provider.rate-limit")
    {
        let until = data["retryAfterMs"].as_i64().filter(|ms| *ms >= 0).map(|ms| now.saturating_add(ms));
        return Why::Limit { until };
    }
    if matches!(status, Some(503 | 529)) {
        return Why::Failed("The provider is busy. Try again soon.".into());
    }
    Why::Failed(words)
}

/// OpenCode is already trying again. It clears this with a null update when the next step starts.
pub(super) fn retry(update: &Value, now: i64) -> Option<(&'static str, Option<f64>)> {
    let retry = &update["_meta"]["opencode/retry"];
    let error = retry["error"].as_object()?;
    let name = error.get("type")?.as_str()?;
    let status = error.get("status").and_then(Value::as_u64);
    let why = words::no_answer(status, &name.replace('-', " "));
    let wait = retry["nextRetryAt"]
        .as_str()
        .and_then(|at| chrono::DateTime::parse_from_rfc3339(at).ok())
        .map(|at| at.timestamp_millis().saturating_sub(now).max(0) as f64)
        .or_else(|| error.get("retryAfterMs")?.as_u64().map(|ms| ms as f64));
    Some((why, wait))
}

impl Speaks {
    /// A successful reply can still name the old model. Only what the program selected counts.
    pub(super) fn changed(&mut self, result: &Value, effort: bool, desk: &mut Desk) {
        let next = Choices::of(result);
        fn value(option: Option<&Value>) -> Option<&str> {
            option?.get("currentValue")?.as_str()
        }
        let confirmed = self.prompt.as_ref().is_some_and(|(_, _, pick)| {
            let model = pick.model.as_deref().or_else(|| self.choices.now());
            model.is_some()
                && value(next.model.as_ref()) == model
                && (!effort || value(next.effort.as_ref()) == pick.effort.as_deref())
        });
        if next.model.is_some() {
            self.choices.becomes(next);
            if !effort {
                self.tells_models(desk);
            }
        } else {
            // Keep the option ids for a retry. Neither previous selection is certain now.
            for option in [&mut self.choices.model, &mut self.choices.effort].into_iter().flatten() {
                option["currentValue"] = Value::Null;
            }
        }
        if self.prompt.is_none() {
            desk.ended(None, Why::Stopped);
        } else if confirmed {
            self.go_on(desk);
        } else {
            self.prompt = None;
            desk.refused(Why::Failed("OpenCode did not confirm the selection. Choose again.".into()));
        }
    }

    /// OpenCode counts cache reads, writes and reasoning separately. Zero fields are omitted.
    pub(super) fn spent(&mut self, usage: &Value) -> Spent {
        let count = |name: &str| usage[name].as_u64();
        let (cached, kept, thought) = (count("cachedReadTokens"), count("cachedWriteTokens"), count("thoughtTokens"));
        let input = count("inputTokens")
            .and_then(|n| n.checked_add(cached.unwrap_or(0)))
            .and_then(|n| n.checked_add(kept.unwrap_or(0)));
        let output = count("outputTokens").and_then(|n| n.checked_add(thought.unwrap_or(0)));
        let zero = input
            .zip(output)
            .and_then(|(a, b)| a.checked_add(b))
            .filter(|total| Some(*total) == count("totalTokens"))
            .map(|_| 0);
        // A missing total breaks the chain. The next one spans more than one turn.
        let total = self.dollars.take();
        let dollars = total.zip(self.paid).filter(|(now, before)| now >= before).map(|(now, before)| now - before);
        self.paid = total;
        Spent {
            input,
            output,
            cached: cached.or(zero),
            kept: kept.or(zero),
            thought: thought.or(zero),
            dollars,
            memory: self.memory.take(),
        }
    }
}

/// A permission hook may explain why it asks, before any file previews.
pub(super) fn reason(call: &Value, title: String) -> String {
    let Some(first) = list(&call["content"]).first() else { return title };
    let why = text(&first["content"]["text"]).trim();
    if first["type"] != "content" || first["content"]["type"] != "text" || title.contains(why) {
        title
    } else if title.is_empty() || why.contains(&title) {
        why.into()
    } else {
        format!("{title}\n{why}")
    }
}

impl Speaks {
    // A job or MCP event can wake the session. No prompt response or usage report follows.
    fn wake(&mut self, desk: &mut Desk) {
        if !self.following || self.prompts > 0 || self.over.is_some() || desk.stopping() {
            return;
        }
        if !desk.busy() || self.prompt.is_some() && !desk.running() {
            self.calls.clear();
            self.stretch = None;
            desk.runs();
        }
        if desk.own() {
            self.paid = None;
            // There is no end marker. Allow for a pause between streamed chunks and the final suffix.
            desk.refresh = Some(tokio::time::Instant::now() + std::time::Duration::from_secs(2));
        }
    }

    pub(super) fn wakes(&mut self, update: &Value, desk: &mut Desk) {
        match text(&update["sessionUpdate"]) {
            "agent_message_chunk" | "agent_thought_chunk" | "tool_call" | "plan" => self.wake(desk),
            "tool_call_update" if desk.own() => self.wake(desk),
            _ => {}
        }
    }
}

pub(super) const CHILD: &str = "opencode/child-session";

pub(super) fn launcher(call: &Value) -> bool {
    call["kind"] == "think" && matches!(text(&call["name"]), "task" | "subagent")
}

impl Speaks {
    /// The tool returns as soon as the helper starts. On resume there may be no child stream to show instead.
    pub(super) fn sent_child(&self, id: &str, call: &Value, of: Option<&str>, desk: &mut Desk) -> bool {
        if !launcher(call) {
            return false;
        }
        let input = &call["rawInput"];
        let reported = &call["rawOutput"]["metadata"];
        match text(&call["status"]) {
            "failed" => {}
            "completed" => {
                let Some(child) = reported["sessionID"].as_str() else { return false };
                if input["sessionID"] != child || self.helpers.contains_key(child) {
                    return true;
                }
            }
            _ => return true,
        }
        let mut sent = describe(call, desk);
        sent.tool = Tool::Agent;
        sent.target = nova_model::job(text(&input["description"]), text(&input["prompt"]));
        if sent.state == CallState::Done && reported["status"] == "running" {
            sent.result = "Running in the background".into();
        }
        match of {
            Some(of) => desk.helper(of, Event::Call { part: id.into(), call: sent }),
            None => desk.call(id, sent),
        }
        true
    }

    fn child_told(&mut self, name: &str, update: &Value, desk: &mut Desk) {
        let Some(helper) =
            self.helpers.get_mut(name).filter(|it| it.call.state == CallState::Running && it.ending.is_none())
        else {
            return;
        };
        let id = text(&update["toolCallId"]);
        if matches!(text(&update["sessionUpdate"]), "tool_call" | "tool_call_update")
            && (launcher(update) || helper.calls.get(id).is_some_and(launcher))
        {
            helper.said(desk);
            let call = merge(&mut helper.calls, update);
            let part = helper.part.clone();
            self.sent_child(id, &call, Some(&part), desk);
        } else {
            helper.told(update, desk);
        }
    }

    fn child_of(&self, name: &str, parent: &str) -> bool {
        if name.is_empty() || name == self.session || name == parent {
            return false;
        }
        let of = if parent == self.session {
            None
        } else {
            let Some(parent) = self.helpers.get(parent).filter(|it| it.call.state == CallState::Running) else {
                return false;
            };
            Some(&parent.part)
        };
        self.helpers.get(name).is_none_or(|it| it.call.state != CallState::Running || it.of.as_ref() == of)
    }

    fn child_starts(&mut self, name: &str, parent: &str, about: &Value, desk: &mut Desk) {
        if let Some(helper) = self.helpers.get_mut(name).filter(|it| it.call.state == CallState::Running) {
            // A follow-up can start before the last descendant lets us close the previous turn.
            if about["status"] == "running" && helper.ending.take().is_some() {
                helper.said(desk);
                helper.calls.clear();
            }
            return;
        }
        let of = (parent != self.session).then_some(parent);
        let behind = of.and_then(|id| self.helpers.get(id)).is_some_and(|it| it.call.behind);
        if of.is_none() && self.prompts == 0 {
            self.wake(desk);
        }
        if self.prompts == 0 && !behind && !desk.own() {
            return;
        }
        self.part += 1;
        self.stretch = None;
        self.takes_on(name, format!("child-{}", self.part), about, of, desk);
        if (behind || desk.own())
            && let Some(it) = self.helpers.get_mut(name)
        {
            it.call.behind = true;
            if of.is_none() {
                it.tell(desk);
                self.background.insert(it.part.clone(), it.call.target.clone());
                desk.runs_on(&self.background);
            }
        }
    }

    /// Closing a helper would close every descendant in the host. Publish their ends from the leaves up.
    fn child_ends(&mut self, name: &str, state: CallState, said: &str, desk: &mut Desk) {
        let Some(helper) =
            self.helpers.get_mut(name).filter(|it| it.call.state == CallState::Running && it.ending.is_none())
        else {
            return;
        };
        helper.ending = Some((state, said.into()));
        let mut name = name.to_owned();
        loop {
            let Some(helper) = self.helpers.get(&name).filter(|it| it.ending.is_some()) else { return };
            if self
                .helpers
                .values()
                .any(|it| it.of.as_ref() == Some(&helper.part) && it.call.state == CallState::Running)
            {
                return;
            }
            let parent = helper.of.clone();
            let Some((state, said)) = self.helpers.get_mut(&name).and_then(|it| it.ending.take()) else { return };
            self.helper_ends(&name, state, &said, desk);
            let Some(parent) = parent else { return };
            let Some((id, _)) = self.helpers.iter().find(|(_, it)| it.part == parent) else { return };
            name.clone_from(id);
        }
    }

    pub(super) fn child(&mut self, data: &Value, desk: &mut Desk) {
        let name = text(&data["childSessionId"]);
        let parent = text(&data["parentSessionId"]);
        if data["rootSessionId"] != self.session.as_str() || !self.child_of(name, parent) {
            return;
        }
        match text(&data["type"]) {
            "status" => {
                let state = match text(&data["status"]) {
                    "created" | "running" => return self.child_starts(name, parent, data, desk),
                    "completed" => CallState::Done,
                    "interrupted" => CallState::CutOff,
                    "failed" => CallState::Failed,
                    _ => return,
                };
                self.child_ends(name, state, text(&data["error"]["message"]), desk);
            }
            "update" => {
                let update = &data["update"];
                if update["_meta"].get(CHILD).is_some_and(|child| child["id"] != name || child["parentID"] != parent) {
                    return;
                }
                if !self.helpers.contains_key(name) {
                    self.child_starts(name, parent, data, desk);
                }
                self.child_told(name, update, desk);
            }
            _ => {}
        }
    }

    pub(super) fn projected_child(&mut self, update: &Value, desk: &mut Desk) {
        let child = &update["_meta"][CHILD];
        let (name, parent) = (text(&child["id"]), text(&child["parentID"]));
        if self.prompts == 0 || !self.child_of(name, parent) {
            return;
        }
        self.child_starts(name, parent, child, desk);
        if let Some(helper) = self.helpers.get_mut(name) {
            helper.projected = true;
            self.child_told(name, update, desk);
        }
    }

    pub(super) fn end_projections(&mut self, why: &Why, desk: &mut Desk) {
        let state = match why {
            Why::Done => CallState::Done,
            Why::Stopped | Why::CutOff => CallState::CutOff,
            Why::Failed(_) | Why::Limit { .. } => CallState::Failed,
        };
        let running = self.helpers.iter().filter(|(_, it)| it.projected && it.call.state == CallState::Running);
        let names: Vec<_> = running.map(|(name, _)| name.clone()).collect();
        for name in names {
            self.child_ends(&name, state, "", desk);
        }
    }

    pub(super) fn child_asks(&self, params: &Value, desk: &mut Desk) -> bool {
        if params["sessionId"] != self.session.as_str() {
            return false;
        }
        desk.asker = None;
        let Some(child) = params["toolCall"]["_meta"].get(CHILD) else { return true };
        let Some(helper) = self.helpers.get(text(&child["id"])) else { return false };
        let parent = text(&child["parentID"]);
        let belongs = match &helper.of {
            None => parent == self.session,
            Some(part) => self.helpers.get(parent).is_some_and(|it| it.part == *part),
        };
        // Questions wait in a separate queue. After the helper closed, the root can still answer one.
        let state = helper.ending.as_ref().map_or(&helper.call.state, |(state, _)| state);
        if !belongs || !matches!(state, CallState::Running | CallState::Done) {
            return false;
        }
        if helper.call.state == CallState::Running {
            desk.asker = Some(helper.part.clone());
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_the_person_gave_it_stays_and_ours_comes_behind() {
        let theirs = json!({
            "model": "partner/one",
            "permissions": [{"action": "shell", "resource": "*", "effect": "allow"}],
            "agents": {"build": {"steps": 5}, "theirs": {"mode": "primary"}},
            "policies": [{"action": "tool.use", "resource": "shell:sudo *", "effect": "deny"}],
        });
        for (rights, edits) in [(Rights::Auto, false), (Rights::Asks, true)] {
            let all: Value = serde_json::from_str(&rules(rights, &theirs.to_string()).unwrap()).unwrap();
            assert_eq!((&all["model"], &all["agents"]["build"]["steps"]), (&json!("partner/one"), &json!(5)));
            assert_eq!(all["agents"]["theirs"], theirs["agents"]["theirs"]);
            assert_eq!(all["permissions"][0], theirs["permissions"][0]);
            assert_eq!(all["permissions"][1], json!({"action": "shell", "resource": "*", "effect": "ask"}));
            assert_eq!(all["policies"][0], theirs["policies"][0]);
            assert_eq!(all.to_string().contains("edit"), edits, "{rights:?}");
        }
    }

    #[test]
    fn nobody_adds_to_what_cannot_be_read() {
        for text in ["{", "[]", "3", r#"{"permission":{"bash":"ask"}}"#, r#"{"permissions":{}}"#, r#"{"agents":[]}"#] {
            assert_eq!(rules(Rights::Auto, text), None, "{text}");
        }
        let one = rules(Rights::Auto, " ").unwrap();
        assert!(!one.contains("allow"), "{one}");
    }
}
