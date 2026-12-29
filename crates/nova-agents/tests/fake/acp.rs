//! Speaks the Agent Client Protocol.

#[path = "common.rs"]
mod common;
use common::*;
use serde_json::{Value, json};
use std::env;

#[derive(Default)]
struct Acp {
    printed: String,
    tool: Option<fn(&Value, &str) -> String>,
    start: String,
    open: Value,
    model: String,
    effort: String,
    about: String,
    prompt: Value,
    /// What the prompt is called, by who sent it.
    key: Value,
    id: Value,
    running: bool,
    prompt_required: bool,
    /// It talks about something else than the prompt.
    own: bool,
    asked: bool,
    /// Which of those that speak it with words of their own. Nothing: one that says what it can by itself.
    who: &'static str,
    mode: String,
    more: Vec<Value>,
    /// The requests with words for the turn that have no answer yet.
    ids: Vec<Value>,
    /// What is in its memory.
    used: u64,
    /// So often it does not end its helper.
    no: u32,
    /// What comes a moment after the end of the turn.
    later: Option<Value>,
}

/// It has the command of the one that it is called as. In a folder with this file nobody is signed in.
fn usage() {
    let own = env::current_exe().unwrap_or_default();
    if own.with_file_name("signed out").exists() {
        eprintln!("Error: Not signed in as someone@example.com. Run `grok login`.");
        std::process::exit(1);
    }
    if own.with_file_name("a team").exists() {
        println!("Usage limits are managed by your team.");
        return;
    }
    let bucket = |window: &str, left: f64| json!({"window": window, "remaining_fraction": left, "reset_time": "2026-12-27T10:00:00Z"});
    let group = |name: &str, left| json!({"name": name, "buckets": [bucket("weekly", left), bucket("5h", 1.0)]});
    let groups = json!([group("Gemini Models", 0.2), group("Claude and GPT Models", 1.0)]);
    let said = if own.file_stem().is_some_and(|it| it == "agy") {
        json!({"status": "SUCCESS", "command": {"name": "usage", "data": {"groups": groups}}})
    } else {
        json!({"status": "ok", "plan": "Premium", "period": "weekly", "usedPercent": 27.02, "resetsAt": "2026-12-27T10:00:00Z"})
    };
    println!("{said}");
}

#[allow(dead_code, reason = "Devin has a program of its own")]
pub fn main() {
    if let Some(profile) = env::args().nth(1).and_then(|s| s.strip_prefix("--as=").map(String::from)) {
        // The same folder can simulate a lost talk, failed startup or sign-out for every driver.
        let scenario = start();
        // Starting a helper does not change which modes this command offers.
        return named(if matches!(scenario.as_str(), "" | "bare helper") { &profile } else { &scenario }, None);
    }
    if env::args().skip(1).eq(["usage", "--json"]) {
        return usage();
    }
    run(Acp { start: start(), model: "small".into(), effort: "low".into(), ..Acp::default() });
}

/// What a new command offers: an explicit ask mode, one to switch to, or the older mode list.
#[allow(dead_code, reason = "used by the engine tests as well as the fake program")]
pub fn named(profile: &str, tool: Option<fn(&Value, &str) -> String>) {
    let mode = match profile {
        "already" | "shop" | "versionless" | "refuses-model" | "refuses-by-update" => "ask",
        "switch" | "legacy" | "stubborn" | "before" | "old-helper" | "early-helper" => "bypass",
        _ => "",
    };
    run(Acp {
        start: profile.into(),
        tool,
        model: "small".into(),
        effort: "low".into(),
        mode: mode.into(),
        ..Acp::default()
    });
}

/// Devin and Antigravity are told their mode in the protocol. No turn of either was seen, so this is what they answer to
/// `initialize` and `session/new`, what their makers write, and names in the program of Devin. One more prompt goes into the
/// turn: as others of the protocol take that, the one before ends and the turn goes on under the new one.
/// Grok was seen (`tests/seen/grok.jsonl`), and how it hears words in a turn stands in its source.
#[allow(dead_code, reason = "one that says by itself what it can is none of them")]
pub fn known(who: &'static str) {
    if env::args().skip(1).eq(["usage", "--json"]) {
        return usage();
    }
    let start = start();
    if env::args().skip(1).collect::<Vec<_>>().ends_with(&["login".into(), "--status".into()]) {
        std::process::exit(i32::from(who != "antigravity" || start == "signed out"));
    }
    let mode = match who {
        "grok" => "",
        _ if ["loose", "stubborn", "says no mode"].contains(&&*start) => "bypass",
        "devin" => "accept-edits",
        _ => "default",
    };
    run(Acp { start, model: "small".into(), effort: "low".into(), who, mode: mode.into(), ..Acp::default() });
}

fn reply(id: &Value, result: Value) {
    send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn fail(id: &Value, code: i64, message: &str) {
    send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}));
}

/// What Grok says beside the protocol, as its source has it.
fn beside(update: Value) {
    beside_of("s1", update);
}

/// Of its memory and its requests each helper says the same under its own session.
fn beside_of(session: &str, update: Value) {
    send(
        json!({"jsonrpc": "2.0", "method": "_x.ai/session/update", "params": {"sessionId": session, "update": update}}),
    );
}

/// A helper of Grok has a session of its own. The call that sends it has what it was told.
fn spawns(id: &str, child: &str, title: &str, task: &str, behind: bool) {
    let input = json!({"description": title, "prompt": task, "subagent_type": "explore", "run_in_background": behind});
    send(update(json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": "spawn_subagent", "kind": "other",
        "status": "in_progress", "rawInput": input})));
    beside(json!({"sessionUpdate": "subagent_spawned", "subagent_id": child, "child_session_id": child,
        "parent_session_id": "s1", "subagent_type": "explore", "description": title, "model": "small"}));
}

/// The models of Grok, with how much each can keep in mind.
fn models() -> Value {
    let more = json!({"reasoningEfforts": [{"id": "low"}, {"id": "high"}], "totalContextTokens": 200_000});
    let model = |id: &str, name: &str| json!({"modelId": id, "name": name, "_meta": more});
    json!({"currentModelId": "small", "availableModels": [model("small", "Small"), model("big", "Big")]})
}

fn finishes(id: &str, child: &str, status: &str, more: Value) {
    let mut done = json!({"sessionUpdate": "subagent_finished", "subagent_id": child, "child_session_id": child,
        "status": status, "tool_calls": 1, "turns": 1, "duration_ms": 5});
    done.as_object_mut().into_iter().for_each(|done| done.extend(more.as_object().cloned().unwrap_or_default()));
    beside(done);
    send(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed"})));
}

fn update(update: Value) -> Value {
    json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "s1", "update": update}})
}

impl Acp {
    /// A tool of a server, as each program really asked for one on 28 December 2026: Antigravity 1.6.4 through its wrapper and
    /// by itself, Devin 3000.18.13. Grok's is from its published code.
    fn uses_server(&mut self, what: &str) {
        let words: Vec<_> = what.split(' ').collect();
        let [form, server, tool] = words[..] else { panic!("{what}") };
        let id = words.concat();
        let given = if self.start == "shop" { json!({"what":"tea"}) } else { json!({"cup": "blue"}) };
        let (tool, given) = match tool.split_once('=') {
            Some((name, choice)) => (name, json!({"tool": choice, "arguments": given})),
            None => (tool, given),
        };
        let wrapped = json!({"Arguments": given, "ServerName": server, "ToolName": tool});
        let (name, title) = (format!("mcp__{server}__{tool}"), format!("Calling {tool} from {server}"));
        let agy = |name: &str, kind: &str, title: &str, input: &Value| {
            json!({"toolCallId": id, "name": name, "args": input, "status": "pending", "kind": kind, "title": title,
                "rawInput": input})
        };
        let mut before = None;
        let call = match form {
            "direct" => agy(&name, "other", &title, &given),
            "wrapped" => agy("call_mcp_tool", "execute", &format!("MCP Tool {tool}"), &wrapped),
            // It says of itself that it only reads.
            "reads" => agy("call_mcp_tool", "read", &format!("MCP Tool {tool}"), &wrapped),
            "blind" => agy("call_mcp_tool", "execute", "MCP Tool", &json!({"Arguments": given})),
            "strange" => agy("other_wrapper", "other", "other_wrapper", &json!({"server": server, "tool": tool})),
            "itself" => agy(&format!("mcp_{server}_{tool}"), "other", &format!("Run mcp_{server}_{tool}"), &given),
            "grok" => json!({"toolCallId": id, "title": format!("{server}__{tool}"), "kind": "other",
                "rawInput": {"tool_name": format!("{server}__{tool}"), "tool_input": given, "variant": "UseTool"},
                "_meta": {"x.ai/tool": {"name": "use_tool", "namespace": "grok_build", "version": 1}}}),
            "late" => {
                before = Some(json!({"sessionUpdate": "tool_call", "toolCallId": id, "name": "call_mcp_tool",
                    "status": "in_progress", "kind": "execute", "title": "MCP Tool"}));
                json!({"toolCallId": id, "rawInput": wrapped})
            }
            _ => {
                if form == "helper" {
                    send(Self::pear());
                }
                let own = json!({"cognition.ai/toolName": name, "cognition.ai/eventType": "mcp_tool_call",
                    "cognition.ai/inferenceToolName": name});
                before =
                    Some(json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": title, "rawInput": given,
                    "_meta": own}));
                let mut call = json!({"toolCallId": id, "_meta": {"cognition.ai/permissionRule": name}});
                if form == "helper" {
                    call["_meta"]["cognition.ai/subagent_context"] = json!({"parentAgentId": "a1", "runId": "r1"});
                }

                call
            }
        };
        before.into_iter().for_each(|it| send(update(it)));
        let option = |id: &str, kind: &str| json!({"optionId": id, "kind": kind, "name": id});
        let options = [option("one", "allow_once"), option("all", "allow_always"), option("no", "reject_once")];
        self.ask("session/request_permission", json!({"sessionId": "s1", "toolCall": call, "options": options}));
    }

    fn pear() -> Value {
        let started = json!({"agentId": "a1", "title": "Pear", "task": "Look at the pear.", "isBackground": false});
        update(json!({"sessionUpdate": "tool_call", "toolCallId": "call-a1", "title": "Tool", "kind": "other",
            "status": "in_progress", "_meta": {"cognition.ai/subagent_started": started}}))
    }

    fn old_pear() -> Value {
        let mut line = Self::pear();
        line["params"]["_meta"] = json!({"promptId": "previous"});
        line
    }

    /// It is told its mode, and takes words as one more prompt.
    fn moded(&self) -> bool {
        !self.mode.is_empty()
    }

    fn options(&self) -> Value {
        let mut all = json!([
            {"id": "model", "category": "model", "type": "select", "currentValue": self.model, "options": [
                {"group": "g", "name": "All", "options": [{"value": "small", "name": "Small"}, {"value": "big", "name": "Big"},
                    {"value": "deaf", "name": "Hangs when it is picked"}]}]},
            {"id": "think", "category": "thought_level", "type": "select", "currentValue": self.effort, "options": [
                {"value": "low", "name": "Low"}, {"value": "high", "name": "High"}]},
        ]);
        if self.moded() && self.start != "legacy" {
            let one = |mode: &str| json!({"value": mode, "name": mode});
            let names: &[&str] = match self.who {
                "devin" => &["accept-edits", "smart", "ask", "plan", "bypass"],
                "" => &["ask", "bypass"],
                _ => &["default", "accept-edits", "auto", "plan"],
            };
            let there = |name: &&&str| self.start != "no auto" || !["auto", "smart"].contains(*name);
            let options: Vec<_> = names.iter().filter(there).map(|name| one(name)).collect();
            let mode = json!({"id": "mode", "category": "mode", "type": "select", "currentValue": self.mode, "options": options});
            all.as_array_mut().into_iter().for_each(|all| all.insert(0, mode.clone()));
        }
        all
    }

    /// What it does behind `/`.
    fn offers(&self) {
        let names: &[&str] = match self.who {
            "devin" => &["login", "bypass", "smart", "upload-secrets", "review"],
            "grok" => &["always-approve", "review"],
            _ => &["review"],
        };
        let all: Vec<_> =
            names.iter().map(|name| json!({"name": name, "description": "Look at a pull request"})).collect();
        send(update(json!({"sessionUpdate": "available_commands_update", "availableCommands": all})));
    }

    fn over(&mut self, reason: &str) {
        self.has_them();
        self.running = false;
        self.used = USED;
        send(update(json!({"sessionUpdate": "usage_update", "used": 105, "size": 1000})));
        let usage = json!({"inputTokens": 10, "outputTokens": 3, "thoughtTokens": 2, "cachedReadTokens": 90,
            "cachedWriteTokens": 4, "totalTokens": 105});
        reply(&self.prompt, json!({"stopReason": reason, "usage": usage}));
        for more in self.more.drain(..) {
            reply(&more, json!({"stopReason": reason}));
        }
        if self.moded() {
            return;
        }
        // Some say more after the end, when the next prompt may be there already.
        let mut late =
            update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "late"}}));
        late["params"]["_meta"] = json!({"promptId": self.key});
        send(late);
    }

    /// Grok says of every word that it has it, whatever becomes of it.
    fn has_them(&mut self) {
        if self.who == "grok" {
            self.ids.drain(..).for_each(|id| reply(&id, json!({"result": {"status": "queued"}})));
        }
    }

    /// Words that came when no turn ran are the prompt of a turn of its own, as in its `queue_interjection_fallback_prompt`.
    fn starts_anew(&mut self) {
        self.has_them();
        self.wakes();
        let words = self.words("read all the same");
        send(words);
    }

    fn ask(&mut self, method: &str, params: Value) {
        self.asked = true;
        send(json!({"jsonrpc": "2.0", "id": 0, "method": method, "params": params}));
    }
}

impl Fake for Acp {
    fn hear(&mut self, line: Value) -> Option<In> {
        let params = &line["params"];
        let Some(method) = line["method"].as_str() else {
            if line["error"].is_object() {
                return Some(In::Refused);
            }
            if !std::mem::take(&mut self.asked) {
                return None;
            }
            if line["result"]["action"].is_string() {
                return Some(In::Answer(picked(&line["result"]["content"])));
            }
            let outcome = &line["result"]["outcome"];
            let answer = match outcome["optionId"].as_str() {
                Some("one") => "allowed".into(),
                Some("all") => "always".into(),
                Some("plan_accept_edits") => "went on".into(),
                Some("plan_bypass") => "let loose".into(),
                Some(_) => "denied".into(),
                None => picked(&line["result"]["answers"]),
            };
            if self.start == "shop" {
                let result = self.tool.unwrap()(&self.open, &answer);
                send(self.words(&result));
                self.over("end_turn");
                return None;
            }
            return Some(In::Answer(answer));
        };
        self.id = line["id"].clone();
        if method == "session/new" {
            // Beside a program with this file it writes down that a talk was opened.
            let file = env::current_exe().unwrap_or_default().with_file_name("opened");
            if let Ok(mut file) = std::fs::OpenOptions::new().append(true).open(file) {
                _ = std::io::Write::write_all(&mut file, b"one\n");
            }
        }
        match method {
            "initialize" if self.start == "wrong-version" => reply(&self.id, json!({"protocolVersion": 9})),
            "session/new" if self.start == "no-session" => reply(&self.id, json!({})),
            "initialize" if self.who.is_empty() && self.moded() => {
                let mut hello = json!({
                    "protocolVersion": 1,
                    "agentCapabilities": {"loadSession": true, "promptCapabilities": {"image": true}},
                    "_meta": {"steering": {"supported": true}},
                });
                if self.start != "versionless" {
                    hello["agentInfo"] = json!({"name": self.start, "version": "1.2.3"});
                }
                reply(&self.id, hello);
            }
            "initialize" if !self.who.is_empty() => {
                let own = match self.who {
                    "devin" => json!({"cognition.ai/midTurnPrompts": true}),
                    "grok" => json!({"x.ai/fake": true}),
                    _ => json!({"antigravity": {"turnUsage": true}}),
                };
                let able = json!({"loadSession": true, "promptCapabilities": {"image": true}, "_meta": own});
                let agent = json!({"name": self.who, "version": "1.2.3"});
                let mut hello = json!({"protocolVersion": 1, "agentInfo": agent, "agentCapabilities": able});
                if self.who == "grok" {
                    let token = json!({"id": "cached_token"});
                    let ways = [token].into_iter().filter(|_| self.start != "signed out");
                    hello["authMethods"] = ways.chain([json!({"id": "grok.com"})]).collect();
                    hello["_meta"] = json!({"modelState": models()});
                }
                reply(&self.id, hello);
            }
            "initialize" => reply(
                &self.id,
                json!({
                    "protocolVersion": 1,
                    "agentInfo": {"name": "Fake", "version": "1.2.3"},
                    "agentCapabilities": {"loadSession": true, "promptCapabilities": {"image": true}, "_meta": {"x.ai/fake": true}},
                    "_meta": {"steering": {"supported": true}},
                }),
            ),
            "session/new" | "session/load" if matches!(self.start.as_str(), "signed out" | "sign-in-needed") => {
                fail(&self.id, -32000, "Authentication required");
            }
            "session/load" if self.start == "lost" => fail(&self.id, -32603, "Session s1 not found"),
            "session/new" | "session/load" => {
                self.open = params.clone();
                if method == "session/load" {
                    // The whole old talk again.
                    send(update(
                        json!({"sessionUpdate": "user_message_chunk", "content": {"type": "text", "text": "old"}}),
                    ));
                    send(update(
                        json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "old"}}),
                    ));
                }
                let mut opened = json!({"sessionId": "s1", "configOptions": self.options()});
                if self.start == "legacy" {
                    opened["modes"] = json!({"currentModeId": self.mode, "availableModes": [
                        {"id": "ask", "name": "Ask"}, {"id": "bypass", "name": "Bypass"}]});
                }
                if self.who == "grok" {
                    opened["models"] = models();
                }
                reply(&self.id, opened);
                self.offers();
            }
            "session/set_mode" if self.start == "legacy" => {
                self.mode = params["modeId"].as_str()?.into();
                send(update(json!({"sessionUpdate": "current_mode_update", "currentModeId": self.mode})));
                reply(&self.id, json!({}));
            }
            "session/set_config_option" => {
                let value = params["value"].as_str()?.to_owned();
                if value == "deaf" {
                    return None;
                }
                if params["configId"] == "mode" {
                    if self.start == "before" {
                        self.ask(
                            "session/request_permission",
                            json!({"sessionId": "s1",
                            "toolCall": {"toolCallId": "early", "title": "rm x"},
                            "options": [{"optionId": "one", "kind": "allow_once", "name": "Yes"}]}),
                        );
                    } else if matches!(&*self.start, "old-helper" | "early-helper") {
                        send(if self.start == "old-helper" { Self::old_pear() } else { Self::pear() });
                    } else if !["stubborn", "says no mode"].contains(&&*self.start) {
                        self.mode = value
                    }
                } else if params["configId"] == "model" {
                    if self.start == "refuses-by-update" {
                        send(update(json!({"sessionUpdate": "config_option_update", "configOptions": self.options()})));
                        reply(&self.id, json!({}));
                        return None;
                    }
                    if self.start != "refuses-model" {
                        self.model = value
                    }
                } else {
                    self.effort = value
                }
                let mute = self.start == "says no mode" && params["configId"] == "mode";
                reply(&self.id, if mute { json!({}) } else { json!({"configOptions": self.options()}) });
            }
            "session/prompt" if self.who.is_empty() && self.mode == "bypass" => {
                fail(&self.id, -32603, "Sent a prompt before asking.");
            }
            "session/prompt" if self.running && no_back(&params.to_string()) => fail(&self.id, -32603, "not now"),
            "session/prompt" if self.running && self.moded() => {
                if self.who == "antigravity" {
                    // Seen of 1.6.4: the one before has its answer at once, long before this one is read.
                    let before = std::mem::replace(&mut self.prompt, self.id.clone());
                    reply(&before, json!({"stopReason": "end_turn"}));
                } else {
                    self.more.push(self.id.clone());
                }
                return Some(In::Steer(params["prompt"][0]["text"].as_str()?.into()));
            }
            "session/prompt" => {
                (self.prompt, self.key) = (self.id.clone(), params["_meta"]["promptId"].clone());
                let blocks = params["prompt"].as_array()?;
                if blocks.len() > 1 {
                    self.about = blocks[0]["text"].as_str()?.into();
                    if blocks.last()?["text"].as_str()?.starts_with('/') {
                        // It looks for a slash only where the whole prompt begins.
                        return Some(In::Say("words only".into()));
                    }
                }
                let words = blocks.last()?["text"].as_str()?;
                if words == "refuse after old helper" {
                    send(Self::old_pear());
                    return Some(In::Say("refuse".into()));
                }
                if words == "steer after mode change" {
                    self.mode = "bypass".into();
                    send(update(json!({"sessionUpdate": "current_mode_update", "currentModeId": self.mode})));
                    return Some(In::Say("steer".into()));
                }
                if words == "steer after model change" {
                    self.model = "big".into();
                    send(update(json!({"sessionUpdate": "config_option_update", "configOptions": self.options()})));
                    return Some(In::Say("steer".into()));
                }
                if let Some(tool) = self.tool {
                    self.began();
                    if self.start == "shop" {
                        if words.starts_with("Swarm seat ") {
                            self.uses_server("direct nova shop__buy");
                        } else {
                            self.over("end_turn");
                        }
                        return None;
                    }
                    send(self.words(&tool(&self.open, words)));
                    self.over("end_turn");
                    return None;
                }
                return Some(In::Say(words.into()));
            }
            "_x.ai/interject" | "_session/steering" if no_back(&params.to_string()) => {
                fail(&self.id, -32603, "not now")
            }
            // It has them, and says no word when it reads them.
            "_x.ai/interject" if self.running && self.who == "grok" => {
                self.ids.push(self.id.clone());
                return Some(In::Steer(params["text"].as_str()?.into()));
            }
            "_x.ai/compact_conversation" => return Some(In::Shorten),
            "_x.ai/subagent/cancel" if self.no > 0 => {
                self.no -= 1;
                fail(&self.id, -32603, "not now");
            }
            "_x.ai/subagent/cancel" => {
                let child = &params["subagentId"];
                let outcome = json!({"kind": "cancelled"});
                reply(&self.id, json!({"result": {"subagentId": child, "cancelled": true, "outcome": outcome}}));
                finishes("job", child.as_str()?, "cancelled", json!({}));
                return Some(In::Answer(String::new()));
            }
            "_x.ai/interject" => {
                self.ids.push(self.id.clone());
                self.starts_anew();
                self.end(End::Done);
            }
            "_session/steering" if self.running => {
                self.ids.push(self.id.clone());
                self.prompt_required = params["_meta"]["steering"]["idleBehavior"] == "promptRequired";
                return Some(In::Steer(params["prompt"][0]["text"].as_str()?.into()));
            }
            "_session/steering" => self.misses(),
            "session/cancel" => return Some(In::Stop),
            _ => {}
        }
        None
    }

    fn began(&mut self) {
        // The protocol has no word for it.
        self.running = true;
    }

    fn wakes(&mut self) {
        // As Grok would say it. The protocol itself has no such thing.
        self.own = true;
    }

    fn joins(&mut self) {}

    fn words(&mut self, more: &str) -> Value {
        let mut line =
            update(json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": more}}));
        if self.own {
            line["params"]["_meta"] = json!({"promptId": "task-completed-7"});
        }
        line
    }

    fn thought(&mut self, more: &str) {
        send(update(json!({"sessionUpdate": "agent_thought_chunk", "content": {"type": "text", "text": more}})));
    }

    fn starts(&mut self, id: &str, did: &Did) {
        let file = env::current_dir().unwrap_or_default().join("src/lib.rs");
        let (kind, title, input, place) = match did {
            Did::Read => ("read", "Read src/lib.rs", json!({"path": file}), json!([{"path": file}])),
            Did::Test => ("execute", "Run the tests", json!({"command": "cargo test"}), json!([])),
            Did::Fail => ("execute", "false", json!({"command": "false"}), json!([])),
            Did::Edit => ("edit", "Edit", json!({"file_path": file}), json!([{"path": file}])),
            Did::Color => ("other", "nova color", json!({"word": "x"}), json!([])),
        };
        send(update(
            json!({"sessionUpdate": "tool_call", "toolCallId": id, "title": title, "kind": kind, "status": "pending",
            "rawInput": input, "locations": place}),
        ));
        send(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "in_progress"})));
    }

    fn background(&mut self) {
        send(update(json!({"sessionUpdate":"tool_call","toolCallId":"job","title":"Build",
            "kind":"execute","status":"in_progress","rawInput":{"command":"cargo test","run_in_background":true}})));
    }

    fn preview(&self) {
        send(update(json!({"sessionUpdate":"tool_call_update","toolCallId":"c1","status":"in_progress",
            "content":[{"type":"content","content":{"type":"text","text":"compiling"}}]})));
    }

    fn stay(&mut self, all: &str) {
        common::leaves(all);
        for (i, command) in all.split(' ').enumerate() {
            send(update(json!({"sessionUpdate": "tool_call", "toolCallId": format!("bg{i}"),
                "kind": "execute", "status": "in_progress", "title": command,
                "rawInput": {"command": command, "run_in_background": true}})));
        }
    }

    fn prints(&mut self, id: &str, more: &str) {
        self.printed.push_str(more);
        let content = json!([{"type": "content", "content": {"type": "text", "text": self.printed}}]);
        send(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "in_progress",
            "content": content})));
    }

    fn ends(&mut self, id: &str, did: &Did) {
        let text = |text: &str| json!([{"type": "content", "content": {"type": "text", "text": text}}]);
        let (content, output) = match did {
            Did::Read => (text("one\ntwo\n"), Value::Null),
            Did::Test => (text(TESTS), json!({"exit_code": 0})),
            Did::Fail => (text("oh no"), json!({"metadata": {"exit": 3}})),
            Did::Edit => (
                json!([{"type": "diff", "path": "src/lib.rs", "oldText": "a\nb\n", "newText": "a\nc\nd\n"}]),
                Value::Null,
            ),
            Did::Color => (text("teal"), Value::Null),
        };
        send(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": id, "status": "completed",
            "content": content, "rawOutput": output, "locations": []})));
    }

    fn plan(&mut self, first: &str, second: &str) {
        let name = |state| match state {
            "done" => "completed",
            "now" => "in_progress",
            _ => "pending",
        };
        let entry = |text: &str, state| json!({"content": text, "priority": "medium", "status": name(state)});
        send(update(json!({"sessionUpdate": "plan", "entries": [entry("Look", first), entry("Fix", second)]})));
    }

    fn choice(&mut self) {
        if self.who == "devin" {
            let one = |name: &str| json!({"const": name, "title": name});
            let drink = json!({"type": "string", "title": "Tea or coffee?", "oneOf": [one("Tea"), one("Coffee")]});
            let form = json!({"type": "object", "properties": {"drink": drink}, "required": ["drink"]});
            let params = json!({"sessionId": "s1", "mode": "form", "message": "Drink", "requestedSchema": form});
            return self.ask("elicitation/create", params);
        }
        let question = json!({"id": "drink", "header": "Drink", "question": "Tea or coffee?", "multiSelect": false, "options": options()});
        self.ask("_x.ai/ask_user_question", json!({"sessionId": "s1", "questions": [question]}));
    }

    fn permission(&mut self, always: bool) {
        let call = json!({"toolCallId": "p1", "title": "It deletes a file", "kind": "execute", "rawInput": {"command": "rm x"}});
        let option = |id: &str, kind: &str, name: &str| json!({"optionId": id, "kind": kind, "name": name});
        let mut options = vec![option("one", "allow_once", "Yes"), option("no", "reject_once", "No")];
        options.extend(always.then(|| option("all", "allow_always", "Always")));
        if self.start == "ambiguous" {
            options[1]["optionId"] = "one".into();
        }
        self.ask("session/request_permission", json!({"sessionId": "s1", "toolCall": call, "options": options}));
    }

    /// Grok's asks in the session of its own, and one of Devin says at the call whose it is, as at all others.
    fn helper_asks(&mut self) {
        let mut call = json!({"toolCallId": "h1", "title": "rm x", "kind": "execute", "rawInput": {"command": "rm x"}});
        let session = if self.who == "grok" {
            spawns("call-a1", "a1", "Pear", "Look at the pear.", false);
            "a1"
        } else {
            send(Self::pear());
            call["_meta"] = json!({"cognition.ai/subagent_context": {"parentAgentId": "a1", "runId": "r1"}});
            "s1"
        };
        let option = |id: &str, kind: &str| json!({"optionId": id, "kind": kind, "name": id});
        let options = [option("one", "allow_once"), option("no", "reject_once")];
        self.ask("session/request_permission", json!({"sessionId": session, "toolCall": call, "options": options}));
    }

    /// `computer` as its docs have it. `plan`: the way out of a plan, with the names of its ways as in its program.
    fn uses(&mut self, what: &str) {
        let option = |id: &str, kind: &str| json!({"optionId": id, "kind": kind, "name": id});
        if let Some(what) = what.strip_prefix("server ") {
            return self.uses_server(what);
        }
        let (call, options) = match what {
            "plan" => (
                json!({"toolCallId": "p2", "title": "Ready to code?", "kind": "switch_mode"}),
                vec![
                    option("plan_accept_edits", "allow_once"),
                    option("plan_keep", "allow_once"),
                    option("plan_bypass", "allow_once"),
                    option("reject_once", "reject_once"),
                ],
            ),
            "nothing" => (json!({"toolCallId": "p3"}), vec![option("one", "allow_once"), option("no", "reject_once")]),
            "title" => (
                json!({"toolCallId": "p4", "title": "Run command", "kind": "execute"}),
                vec![option("one", "allow_once"), option("no", "reject_once"), option("all", "allow_always")],
            ),
            _ => (
                json!({"toolCallId": "p4", "title": "", "kind": "other", "rawInput": {"app": "Notes"},
                    "_meta": {"cognition.ai/inferenceToolName": "computer"}}),
                vec![option("one", "allow_once"), option("all", "allow_always"), option("no", "reject_once")],
            ),
        };
        self.ask("session/request_permission", json!({"sessionId": "s1", "toolCall": call, "options": options}));
    }

    fn sends(&mut self, no: u32) {
        self.no = no;
        spawns("job", "a9", "Pear", "Look at the pear.", false);
    }

    fn shortens(&mut self) {
        if self.used == 0 {
            let error =
                json!({"code": -32603, "message": "Internal error", "data": {"kind": "failed", "message": TOO_LITTLE}});
            return send(json!({"jsonrpc": "2.0", "id": self.id, "error": error}));
        }
        // The real one says the number from before twice, and the right one with its next answer.
        let after = if self.start == "unmeasured" { USED } else { SHORT };
        self.used = SHORT;
        beside(json!({"sessionUpdate": "auto_compact_completed", "tokens_before": USED, "tokens_after": after}));
        reply(&self.id, json!({"result": {}}));
    }

    fn was_full(&mut self) {
        if self.who != "grok" {
            return;
        }
        let begins = json!({"sessionUpdate": "auto_compact_started", "tokens_used": USED, "context_window": 1000,
            "percentage": 82, "reason": "full"});
        // That of a helper is not its own.
        beside_of("a9", begins.clone());
        beside_of("a9", json!({"sessionUpdate": "auto_compact_completed", "tokens_before": USED, "tokens_after": 1}));
        // One that was called off is none.
        beside(begins.clone());
        beside(json!({"sessionUpdate": "auto_compact_cancelled", "reason": "user_cancelled"}));
        beside(begins);
        beside(json!({"sessionUpdate": "auto_compact_completed", "tokens_before": USED, "tokens_after": SHORT}));
    }

    fn helpers_first(&mut self) {
        let input = json!({"description": "Draw it", "prompt": "A cat."});
        send(update(json!({"sessionUpdate": "tool_call", "toolCallId": "m1", "title": "art__draw", "kind": "other",
            "status": "in_progress", "rawInput": input})));
        send(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "m1", "status": "completed"})));
        beside(json!({"sessionUpdate": "subagent_spawned", "subagent_id": "a5", "child_session_id": "a5",
            "parent_session_id": "s1", "subagent_type": "explore", "description": "Pear", "model": "small"}));
        let input = json!({"description": "Pear", "prompt": "Look at the pear.", "subagent_type": "explore"});
        send(update(
            json!({"sessionUpdate": "tool_call", "toolCallId": "s5", "title": "spawn_subagent", "kind": "other",
            "status": "in_progress", "rawInput": input}),
        ));
        finishes("s5", "a5", "completed", json!({"output": "A pear."}));
    }

    fn helpers(&mut self) {
        if self.who == "grok" {
            let of = |child: &str, mut line: Value| {
                line["params"]["sessionId"] = child.into();
                send(line);
            };
            spawns("call-a1", "a1", "Read the pages", "Read all pages.", false);
            // A word at a time, as the real one.
            of("a1", self.words("I"));
            of("a1", self.words(" look"));
            of(
                "a1",
                update(json!({"sessionUpdate": "tool_call", "toolCallId": "h1", "title": "ls", "kind": "execute",
                "status": "completed", "rawInput": {"command": "ls"}})),
            );
            finishes("call-a1", "a1", "completed", json!({"output": "All read."}));
            spawns("call-a2", "a2", "Read the pages", "Read all pages.", true);
            // Only its start is over.
            send(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "call-a2", "status": "completed"})));
            // Nobody told of this one, and its words are not those of the agent.
            of("a9", self.words("no"));
            self.later = Some(json!({"jsonrpc": "2.0", "method": "_x.ai/session/update", "params": {"sessionId": "s1",
                "update": {"sessionUpdate": "subagent_finished", "subagent_id": "a2", "child_session_id": "a2",
                    "status": "failed", "error": "No pages."}}}));
            return;
        }
        let of = |agent: &str| json!({"cognition.ai/subagent_context": {"parentAgentId": agent, "runId": "r1"}});
        let call = |id: &str, behind: bool| {
            let started = json!({"agentId": id, "title": "Read the pages", "task": "Read all pages.", "profile": "explore",
                "depth": 1, "isBackground": behind, "model": "small"});
            json!({"sessionUpdate": "tool_call", "toolCallId": format!("call-{id}"), "title": "Tool", "kind": "other",
                "status": "in_progress", "_meta": {"cognition.ai/subagent_started": started}})
        };
        let ends = |id: &str, well: bool, said: &str| {
            let done = json!({"agentId": id, "success": well, "summary": said});
            json!({"sessionUpdate": "tool_call_update", "toolCallId": format!("call-{id}"), "status": "completed",
                "_meta": {"cognition.ai/subagent_completed": done}})
        };
        send(update(call("a1", false)));
        for text in ["I", " look"] {
            send(update(
                json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}, "_meta": of("a1")}),
            ));
        }
        send(update(json!({"sessionUpdate": "tool_call", "toolCallId": "h1", "title": "ls", "kind": "execute",
            "status": "completed", "rawInput": {"command": "ls"}, "_meta": of("a1")})));
        send(update(ends("a1", true, "All read.")));
        send(update(call("a2", true)));
        // Only its start is over.
        send(update(json!({"sessionUpdate": "tool_call_update", "toolCallId": "call-a2", "status": "completed"})));
        // Nobody told of this one, and its words are not those of the agent.
        send(update(
            json!({"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "no"}, "_meta": of("a9")}),
        ));
        self.later = Some(update(ends("a2", false, "No pages.")));
    }

    fn odd(&mut self) {
        send(update(json!({"sessionUpdate": "from_the_future", "content": 7})));
        send(json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": "helper", "update":
            {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": "no"}}}}));
        send(json!({"jsonrpc": "2.0", "id": 77, "method": "fs/read_text_file", "params": {"path": "x"}}));
    }

    fn takes(&mut self) {
        for more in self.more.drain(..) {
            reply(&std::mem::replace(&mut self.prompt, more), json!({"stopReason": "end_turn"}));
        }
        self.has_them();
        self.ids.drain(..).for_each(|id| reply(&id, json!({"outcome": "injected"})));
    }

    fn queues(&mut self) {
        self.has_them();
    }

    fn misses(&mut self) {
        if self.who == "grok" {
            let late = std::mem::take(&mut self.ids);
            self.over("end_turn");
            self.ids = late;
            return self.starts_anew();
        }
        self.ids.clear();
        if self.who == "antigravity" {
            return send(self.words("read all the same"));
        }
        if let Some(more) = self.more.pop() {
            // The turn was over, and this is the next one for it.
            reply(&std::mem::replace(&mut self.prompt, more), json!({"stopReason": "end_turn"}));
            return send(self.words("read all the same"));
        }
        if self.prompt_required {
            reply(&self.id, json!({"outcome": "promptRequired"}));
        } else {
            // The adapter starts the missed prompt as a separate turn by default.
            reply(&self.id, json!({"outcome": "startedNewTurn"}));
            send(self.words("started again"));
        }
    }

    fn end(&mut self, how: End) {
        if std::mem::take(&mut self.own) {
            if self.who == "grok" {
                let (reason, result) = match how {
                    End::Done => ("end_turn", ""),
                    End::Stopped => ("cancelled", ""),
                    End::Failed(words) => ("error", words),
                    End::Limit => ("rate_limit", ""),
                };
                let usage = json!({"inputTokens": 7, "outputTokens": 2, "totalTokens": 9});
                let end = json!({"sessionUpdate": "turn_completed", "prompt_id": "task-completed-7",
                    "stop_reason": reason, "agent_result": result, "usage": usage});
                beside(end);
                // What comes after its end opens no other one.
                self.own = true;
                let late = self.words("too late");
                self.own = false;
                send(late);
            }
            return;
        }
        match how {
            End::Done => {
                self.over("end_turn");
                if let Some(later) = self.later.take() {
                    std::thread::sleep(std::time::Duration::from_millis(100));
                    send(later);
                }
            }
            End::Stopped => self.over("cancelled"),
            End::Failed(words) => {
                self.running = false;
                fail(&self.prompt, -32603, words);
            }
            // As OpenCode says it.
            End::Limit => send(json!({"jsonrpc": "2.0", "id": self.prompt, "error": {
                "code": -32603, "message": "Internal error: You've hit your limit",
                "data": {"errorName": "provider.free-limit", "retryAfterMs": 3_600_000, "status": 429}}})),
        }
    }

    fn quick(&mut self) {
        self.over("end_turn");
    }

    fn refuse(&mut self) {
        fail(&self.prompt, -32603, "not now");
    }

    fn names(&self) -> (&str, Value, Value) {
        ("s1", self.prompt.clone(), self.key.clone())
    }

    fn skills(&self) -> Vec<std::path::PathBuf> {
        self.about
            .lines()
            .filter_map(|line| {
                let skill: Value = serde_json::from_str(line.strip_prefix("Skill ")?).ok()?;
                Some(skill["file"].as_str()?.into())
            })
            .collect()
    }

    fn rights(&self) -> String {
        if self.moded() {
            return self.mode.clone();
        }
        std::env::args().skip(1).collect::<Vec<_>>().join(" ")
    }

    fn about(&self) -> String {
        let text = |value: &Value| value.as_str().unwrap_or("").to_owned();
        let all = self.open["mcpServers"].as_array().cloned().unwrap_or_default();
        let tools = all.into_iter().find(|one| one["name"] == common::server()).unwrap_or_default();
        // Told in the protocol alone.
        let proof = text(&tools["env"][0]["value"]) + &std::env::var("NOVA_PROOF").unwrap_or_default();
        format!(
            "about={} tools={} {} {proof} model={} effort={} resume={}",
            self.about,
            text(&tools["command"]),
            text(&tools["args"][0]),
            self.model,
            self.effort,
            text(&self.open["sessionId"]),
        )
    }
}
