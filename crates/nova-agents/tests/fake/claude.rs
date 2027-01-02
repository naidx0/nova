//! Speaks like `claude -p` with lines of JSON both ways.

#[path = "common.rs"]
mod common;
use common::*;
use serde_json::{Value, json};
use std::env;

struct Claude {
    args: Vec<String>,
    /// In which mode it is, whatever it was started with.
    mode: String,
    model: String,
    effort: String,
    message: u32,
    running: bool,
    /// The turn is one that nobody asked for.
    own: bool,
    prompt: Value,
    /// The last message: the prompt, or one that came while a turn was running.
    uuid: Value,
    question: Value,
    /// It has a message that it has not read.
    queued: bool,
    /// Its command waits for a yes.
    asks: bool,
    /// What it waits for is a helper.
    sent: bool,
    /// What it asks before a command.
    hook: Value,
    /// The same for what is outside of Nova.
    outside: Value,
    /// For which tools it asks that.
    matches: String,
    steps: u32,
    dollars: f64,
    /// In its memory. An old one does not say so.
    used: u64,
    /// Its plan is at its end when it compacts.
    no_plan: bool,
    old: bool,
    /// It does not say how small its memory got.
    silent_size: bool,
    /// It says after each turn what the person could say next.
    offers: bool,
    /// So often it does not stop what runs on behind.
    no: u32,
    /// What it calls the talk: the one it goes on with, or its copy of that.
    talk: Value,
    /// What it asks before its model gets a message, and the message that waits for that.
    first: Value,
    waits: Option<String>,
}

/// With this word it asks nobody by itself, not even what is used of the plan, and says what it heard last. What `--settings`
/// says counts more than the person's own file, and that more than what is around it. "0" is a yes too, and nothing is a no.
/// So did 2.1.358. What whoever manages the computer says goes before all of them. Here a file of their own stands for that.
fn quiet() -> bool {
    const WORD: &str = "CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC";
    let says = |it: String| Some(serde_json::from_str::<Value>(&it).ok()?["env"][WORD].as_str()?.to_owned());
    let told = env::args().skip_while(|it| it != "--settings").nth(1).and_then(says);
    let own = |name: &str| {
        let home = std::path::PathBuf::from(env::var_os("CLAUDE_CONFIG_DIR")?);
        std::fs::read_to_string(home.join(name)).ok().and_then(says)
    };
    let managed = own("managed.json");
    managed.or(told).or_else(|| own("settings.json")).or_else(|| env::var(WORD).ok()).is_some_and(|it| !it.is_empty())
}

/// What it was told about time, for a test that asks.
fn limits() {
    if std::path::Path::new("limits").exists() {
        let names =
            ["BASH_MAX_TIMEOUT_MS", "BASH_DEFAULT_BACKGROUND_TIMEOUT_MS", "CLAUDE_CODE_AUTO_BACKGROUND_TIMEOUT_MS"];
        let all = names.map(|name| env::var(name).unwrap_or_else(|_| "none".into())).join(" ");
        std::fs::write("limits", all).expect("record the limits");
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    // A talk begins with that word, too.
    if args.first().is_some_and(|it| it == "-p") && !args.iter().any(|it| it == "--input-format") {
        let says = answer();
        if !args.iter().any(|it| it == "--output-format") {
            return println!("{says}");
        }
        return send(json!({"type": "result", "is_error": false, "result": says,
            "usage": {"input_tokens": 9, "output_tokens": 1}}));
    }
    limits();
    let args: Vec<String> = env::args().collect();
    if let Some(is) = home("CLAUDE_CONFIG_DIR")
        && args[1..].first().is_some_and(|it| it == "auth")
    {
        return println!("{{\"loggedIn\": {is}}}");
    }
    // Who has just brought it here has signed in nowhere yet: a file beside it says so until they do.
    let out = env::current_exe().unwrap_or_default().with_file_name("signed-out");
    if args[1..] == ["auth", "login"] {
        std::fs::remove_file(out).unwrap_or_default();
        return println!("Signed in.");
    }
    if args[1..] == ["auth", "status"] && out.exists() {
        return println!("{{\"loggedIn\": false}}");
    }
    if args[1..] == ["auth", "status"] {
        // One of another make answers something, but not that.
        if args[0].contains("other-make") {
            return println!("all is well");
        }
        println!("{{\n  \"loggedIn\": true,\n  \"email\": \"someone@example.com\",\n  \"orgId\": \"org-1\"\n}}");
        return;
    }
    let start = start();
    let after = |name: &str| args.iter().position(|arg| arg == name).map(|at| args[at + 1].clone()).unwrap_or_default();
    if start == "older" {
        eprintln!("error: unknown option '--resume-session-at'");
        std::process::exit(1);
    }
    if start == "lost" {
        send(json!({"type": "result", "subtype": "error_during_execution", "is_error": true, "total_cost_usd": 0,
            "errors": ["No conversation found with session ID: s1"], "startup_failure_reason": "resume_target_not_found"}));
        std::process::exit(1);
    }
    // It counts over the whole talk, also what was used before it was taken up again.
    let dollars = if after("--resume").is_empty() { 0.0 } else { 0.5 };
    // The words of 2.1.358, for a day on which that word is gone.
    let next = if start == "knows neither" { "" } else { "manual, " };
    let gone = ["knows no default", "knows neither"].contains(&&*start);
    if gone && (after("--permission-mode") == "default" || next.is_empty()) {
        eprintln!(
            "error: option '--permission-mode <mode>' argument 'default' is invalid. Allowed choices are acceptEdits, \
             auto, bypassPermissions, {next}dontAsk, plan."
        );
        std::process::exit(1);
    }
    // Where `auto` is not there the real one is in `default` by itself: https://code.claude.com/docs/en/permission-modes.
    let mode = match (&*start, &*after("--permission-mode")) {
        ("no auto", "auto") => "default".into(),
        // Whoever manages this computer does not allow it.
        ("managed", "bypassPermissions") => "default".into(),
        ("says manual", "auto") => "manual".into(),
        ("says another", "auto") => "careful".into(),
        ("plans", "auto") => "plan".into(),
        ("widens", _) => "bypassPermissions".into(),
        ("goes by itself", _) => "auto".into(),
        (_, mode) => mode.to_owned(),
    };
    let copies = args.iter().any(|it| it == "--fork-session");
    run(Claude {
        talk: match &*start {
            "the same" | "the same, unasked" if copies => after("--resume").into(),
            "without a name" if copies => Value::Null,
            _ => "s1".into(),
        },
        first: Value::Null,
        waits: None,
        mode,
        model: after("--model"),
        effort: after("--effort"),
        args,
        message: 0,
        running: false,
        own: false,
        prompt: Value::Null,
        uuid: Value::Null,
        question: Value::Null,
        queued: false,
        asks: false,
        sent: false,
        hook: Value::Null,
        outside: Value::Null,
        matches: String::new(),
        steps: 0,
        dollars,
        used: 0,
        old: start == "old",
        no_plan: start == "no plan",
        silent_size: start == "unsized",
        offers: false,
        no: 0,
    });
}

impl Claude {
    fn after(&self, name: &str) -> &str {
        self.args.iter().position(|arg| arg == name).map_or("", |at| &self.args[at + 1])
    }

    fn reply(id: &Value, response: Value) {
        send(
            json!({"type": "control_response", "response": {"subtype": "success", "request_id": id, "response": response}}),
        );
    }

    fn ask(&self, id: &str, tool: &str, input: Value, always: bool) {
        let rules = if always { json!([{"type": "addRules", "destination": "localSettings"}]) } else { json!([]) };
        send(json!({"type": "control_request", "request_id": id, "request": {"subtype": "can_use_tool",
            "tool_name": tool, "input": input, "decision_reason": "It deletes a file", "permission_suggestions": rules}}));
    }

    fn sends_as(&mut self, task: &str) {
        self.call("job", "Agent", json!({"description": "Pear", "prompt": "Look at the pear."}));
        send(json!({"type": "system", "subtype": "task_started", "task_id": "a9", "tool_use_id": "job",
            "task_type": task, "is_backgrounded": false, "prompt": "Look at the pear."}));
    }

    fn event(event: Value) -> Value {
        json!({"type": "stream_event", "event": event, "parent_tool_use_id": null, "session_id": "s1"})
    }

    fn block(&mut self, delta: Value) -> Value {
        if self.message == 0 {
            self.message = 1;
            send(Self::event(json!({"type": "message_start", "message": {"id": "m1", "role": "assistant"}})));
        }
        Self::event(json!({"type": "content_block_delta", "index": 0, "delta": delta}))
    }

    fn call(&self, id: &str, name: &str, input: Value) {
        send(Self::event(json!({"type": "content_block_start", "index": 1,
            "content_block": {"type": "tool_use", "id": id, "name": name, "input": {}}})));
        send(
            json!({"type": "assistant", "parent_tool_use_id": null, "uuid": id, "message": {"id": "m1", "role": "assistant",
            "content": [{"type": "tool_use", "id": id, "name": name, "input": input}]}}),
        );
    }

    fn result(&self, id: &str, content: &str, failed: bool, more: Value) {
        send(json!({"type": "user", "parent_tool_use_id": null, "uuid": format!("r{id}"), "tool_use_result": more,
            "message": {"role": "user", "content": [
                {"type": "tool_result", "tool_use_id": id, "content": content, "is_error": failed}]}}));
    }

    fn bounds(&mut self, trigger: &str) {
        self.used = SHORT;
        let now = (!self.silent_size).then_some(SHORT);
        send(json!({"type": "system", "subtype": "compact_boundary", "session_id": "s1",
            "compact_metadata": {"trigger": trigger, "pre_tokens": USED, "post_tokens": now}}));
    }

    fn boundary(&mut self, trigger: &str) {
        self.bounds(trigger);
        let says = "This session is being continued from a previous conversation that ran out of context. The summary below \
            covers the earlier portion of the conversation.\n\nSummary:\nThey said hello.";
        send(
            json!({"type": "user", "isSynthetic": true, "isReplay": false, "session_id": "s1", "parent_tool_use_id": null,
            "message": {"role": "user", "content": says}}),
        );
    }

    fn over(&mut self, more: Value) {
        (self.running, self.message) = (false, 0);
        self.used = self.used.max(USED);
        self.dollars += 0.25;
        let usage = json!({"input_tokens": 6, "cache_creation_input_tokens": 4, "cache_read_input_tokens": 90, "output_tokens": 5,
            "output_tokens_details": {"thinking_tokens": 2}});
        send(Self::event(json!({"type": "message_delta", "usage": usage})));
        let mut line = json!({"type": "result", "subtype": "success", "is_error": false, "result": "", "terminal_reason": "completed",
            "total_cost_usd": self.dollars, "usage": usage,
            "modelUsage": {"helper": {"contextWindow": 9}, "big": {"contextWindow": 1000}}});
        if std::mem::take(&mut self.own) {
            line["origin"] = json!({"kind": "task-notification"});
        } else {
            line["user_message_uuids"] = json!([self.prompt]);
        }
        more.as_object().into_iter().flatten().for_each(|(name, value)| line[name] = value.clone());
        send(line);
        if self.offers {
            send(json!({"type": "prompt_suggestion", "suggestion": "run the test", "uuid": "u", "session_id": "s1"}));
        }
    }
}

impl Fake for Claude {
    fn unasked(&self, what: &str) -> bool {
        self.matches.is_empty() && what != "a plan"
    }

    fn hear(&mut self, line: Value) -> Option<In> {
        let (id, request) = (&line["request_id"], &line["request"]);
        match (line["type"].as_str()?, request["subtype"].as_str().unwrap_or("")) {
            ("control_request", "initialize") => {
                self.offers = request["promptSuggestions"] == true;
                // Without that it waits a minute for an answer, and then goes on without one.
                let waits = |it: &Value| it["timeout"].as_u64().is_some_and(|it| it >= 86_400);
                assert!(request["hooks"]["PreToolUse"].as_array().is_none_or(|all| all.iter().all(waits)), "{request}");
                self.hook = request["hooks"]["PreToolUse"][0]["hookCallbackIds"][0].clone();
                self.outside = request["hooks"]["PreToolUse"][1]["hookCallbackIds"][0].clone();
                // The person can switch off all of them.
                if !std::fs::read_to_string("start").is_ok_and(|it| it.ends_with(", unasked")) {
                    self.first = request["hooks"]["UserPromptSubmit"][0]["hookCallbackIds"][0].clone();
                }
                self.matches = request["hooks"]["PreToolUse"][1]["matcher"].as_str().unwrap_or_default().into();
                Self::reply(
                    id,
                    json!({"claude_code_version": "1.2.3", "models": [
                {"value": "default", "displayName": "Default (recommended)", "resolvedModel": "big-1"},
                {"value": "small", "displayName": "Small", "resolvedModel": "small-1"},
                {"value": "big", "displayName": "Big", "supportedEffortLevels": ["low", "high"], "resolvedModel": "big-1"}],
                "commands": [{"name": "review", "description": "Look at a pull request\nand say what is wrong"}],
                // The name of the plan as its maker has it, which `get_usage` has an older word for.
                "account": {"email": "someone@example.com", "subscriptionType": "Claude Ultra"}}),
                );
            }
            ("control_request", "get_usage") if self.old => {
                send(
                    json!({"type": "control_response", "response": {"subtype": "error", "request_id": id, "error": "no such request"}}),
                );
            }
            ("control_request", "get_usage") => {
                assert_eq!(request["skip_behaviors"], true, "it would read every talk of a week");
                let mut limits = json!({
                    "five_hour": {"utilization": 34, "resets_at": "2027-01-15T08:00:00+00:00"},
                    "seven_day": {"utilization": 61.4, "resets_at": null}, "seven_day_opus": null,
                    "extra_usage": {"is_enabled": true, "monthly_limit": 5000, "used_credits": 1234, "currency": "USD"},
                    "model_scoped": [{"display_name": "Fable", "utilization": 80, "resets_at": null}]});
                if quiet() {
                    // Of yesterday, and of who was signed in then.
                    limits = json!({"seven_day": {"utilization": 92, "resets_at": "2027-01-15T08:00:00+00:00"}});
                }
                if env::var_os("CLAUDE_CONFIG_DIR")
                    .is_some_and(|it| std::path::PathBuf::from(it).join("no-answer").exists())
                {
                    limits = Value::Null;
                }
                Self::reply(
                    id,
                    json!({"session": {"total_cost_usd": self.dollars},
                        "rate_limits_available": true, "subscription_type": "max", "rate_limits": limits}),
                );
            }
            ("control_request", "generate_session_title") if !self.old => {
                assert_eq!(request["persist"], false, "it would stand in the person's own list of talks");
                Self::reply(id, json!({"title": format!("About: {}", request["description"].as_str()?)}));
            }
            ("control_request", "get_context_usage" | "generate_session_title") if self.old => {
                send(
                    json!({"type": "control_response", "response": {"subtype": "error", "request_id": id, "error": "no such request"}}),
                );
            }
            ("control_request", "get_context_usage") => {
                assert_eq!(request["detail"], "summary", "it would ask its maker for every row");
                let row = |id: &str, kind: &str, tokens: u64| json!({"id": id, "name": "In words", "kind": kind, "tokens": tokens});
                let call = |name: &str, tokens: u64| json!({"name": name, "callTokens": 1, "resultTokens": tokens});
                let read = if self.used == USED { 30 } else { 0 };
                Self::reply(
                    id,
                    json!({"totalTokens": self.used, "maxTokens": 980, "rawMaxTokens": 1000,
                    "autoCompactThreshold": 900, "isAutoCompactEnabled": true,
                    "categories": [row("system_prompt", "used", 10), row("mcp_tools", "used", 15), row("memory_files", "used", 5),
                        row("mcp_tools_deferred", "deferred", 500), row("messages", "used", 80),
                        row("autocompact_buffer", "buffer", 100), row("free_space", "free", 795)],
                    "messageBreakdown": {"toolCallsByType": [call("Read", read), call("Bash", 9)]}}),
                );
            }
            ("control_request", "interrupt") => return Some(In::Stop),
            ("control_request", "stop_task") if self.no > 0 => {
                self.no -= 1;
                let no = json!({"subtype": "error", "request_id": id, "error": "No task is running with that id"});
                send(json!({"type": "control_response", "response": no}));
            }
            // As a real one says it: one in front has a number too, and its call says how it ended.
            ("control_request", "stop_task") if request["task_id"] == "a9" => {
                Self::reply(id, json!({}));
                self.result("job", "The helper was stopped", true, json!("Error: The helper was stopped"));
                return Some(In::Answer("stopped".into()));
            }
            ("control_request", "stop_task") if request["task_id"] == "b7" => {
                Self::reply(id, json!({}));
                send(json!({"type": "system", "subtype": "task_notification", "task_id": "b7", "tool_use_id": "job",
                    "status": "stopped", "summary": "It was stopped"}));
                self.leaves(0);
            }
            ("control_request", "background_tasks") => {
                assert!(self.queued, "it would read what was said a step later");
                let moved = request["tool_use_id"] == "job" && !self.asks;
                Self::reply(id, json!({"backgrounded": moved}));
                if moved {
                    let more = if self.sent {
                        json!({"status": "async_launched", "agentId": "b7"})
                    } else {
                        json!({"backgroundTaskId": "b7"})
                    };
                    self.result("job", "Resuming", false, more);
                    return Some(In::Behind);
                }
            }
            ("control_request", "cancel_async_message") if std::path::Path::new("no-back").exists() => {
                send(json!({"type": "control_response",
                    "response": {"subtype": "error", "request_id": id, "error": "not now"}}));
            }
            ("control_request", "cancel_async_message") => {
                let cancelled = !self.running || self.own || std::mem::take(&mut self.queued);
                Self::reply(id, json!({"cancelled": cancelled, "message_uuid": request["message_uuid"]}));
                return self.own.then_some(In::TakenBack);
            }
            ("control_request", "set_model") if request["model"] == "gone" => send(json!({"type": "control_response",
                "response": {"subtype": "error", "request_id": id, "error": "There is no model gone"}})),
            ("control_request", "set_model") => {
                if request["model"] == "slow" {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
                self.model = request["model"].as_str()?.into();
                Self::reply(id, json!({}));
            }
            ("control_request", "apply_flag_settings") => {
                self.effort = request["settings"]["effortLevel"].as_str().unwrap_or("").into();
            }
            ("control_response", _) if line["response"]["request_id"] == "first" => {
                let blocked = line["response"]["response"]["decision"] == "block";
                return self.waits.take().filter(|_| !blocked).map(In::Say);
            }
            ("control_response", _) if line["response"]["request_id"].as_str()?.starts_with("hook") => {
                let said = &line["response"]["response"]["hookSpecificOutput"];
                let denied = said["hookEventName"] == "PreToolUse" && said["permissionDecision"] == "deny";
                let why = said["permissionDecisionReason"].as_str().filter(|_| denied);
                if said["permissionDecision"] == "allow" {
                    return Some(In::Answer("It may.".into()));
                }
                return Some(In::Answer(why.map_or("It runs.".into(), |why| format!("No: {why} "))));
            }
            ("control_response", _) => {
                let response = &line["response"];
                if response["subtype"] == "error" {
                    return Some(In::Refused);
                }
                self.asks = false;
                let answer = &response["response"];
                return Some(In::Answer(match (answer["behavior"] == "allow", self.question.is_null()) {
                    (true, false) => picked(&answer["updatedInput"]["answers"]),
                    (false, false) => "nothing".into(),
                    (true, true) if answer["updatedPermissions"][0]["destination"] == "session" => "always".into(),
                    (true, true) => "allowed".into(),
                    (false, true) => "denied".into(),
                }));
            }
            ("user", _) => {
                self.uuid = line["uuid"].clone();
                let text = line["message"]["content"][0]["text"].as_str()?.to_owned();
                if self.running {
                    return Some(In::Steer(text));
                }
                self.prompt = self.uuid.clone();
                // Its own commands ask no model: what they say is only in the end of the turn.
                if let Some(name) = text.strip_prefix('/').filter(|it| *it != "compact") {
                    self.began();
                    self.running = false;
                    send(
                        json!({"type": "result", "subtype": "success", "is_error": false, "terminal_reason": "completed",
                        "result": format!("Unknown command: /{name}"), "total_cost_usd": self.dollars, "usage": {},
                        "user_message_uuids": [self.prompt]}),
                    );
                    return None;
                }
                if !self.first.is_null() {
                    let input = json!({"hook_event_name": "UserPromptSubmit", "session_id": self.talk, "prompt": text});
                    send(json!({"type": "control_request", "request_id": "first", "request": {
                        "subtype": "hook_callback", "callback_id": self.first, "input": input}}));
                    self.waits = Some(text);
                    return None;
                }
                return Some(if text == "/compact" { In::Shorten } else { In::Say(text) });
            }
            _ => {}
        }
        None
    }

    fn began(&mut self) {
        self.running = true;
        self.question = Value::Null;
        send(json!({"type": "system", "subtype": "init", "session_id": self.talk, "model": "big",
            "permissionMode": self.mode, "user_message_uuids": [self.prompt]}));
        if self.args.iter().any(|it| it == "--fork-session") {
            std::fs::write("heard", "").expect("the folder");
        }
        self.takes();
    }

    fn chatters(&mut self, id: &str, more: &str) {
        send(
            json!({"type": "tool_progress", "tool_use_id": id, "tool_name": "Bash", "output": more, "parent_tool_use_id": null}),
        );
    }

    fn wakes(&mut self) {
        (self.running, self.own) = (true, true);
        send(json!({"type": "system", "subtype": "init", "session_id": "s1", "model": "big",
            "permissionMode": self.mode}));
    }

    fn leaves(&mut self, count: usize) {
        let tasks = vec![json!({"task_id": "b1", "task_type": "local_bash", "description": "sleep"}); count];
        send(json!({"type": "system", "subtype": "background_tasks_changed", "session_id": "s1", "tasks": tasks}));
    }

    fn stay(&mut self, all: &str) {
        common::leaves(all);
        self.leaves(all.split(' ').count());
    }

    fn serves(&mut self, no: u32) {
        self.no = no;
        self.starts("job", &Did::Test);
        send(json!({"type": "system", "subtype": "task_started", "task_id": "b7", "tool_use_id": "job",
            "task_type": "local_bash", "is_backgrounded": true}));
        self.result("job", "It runs", false, json!({"backgroundTaskId": "b7"}));
        self.leaves(1);
    }

    fn sends(&mut self, no: u32) {
        self.no = no;
        self.sends_as("local_agent");
    }

    fn clouds(&mut self) {
        self.sends_as("remote_agent");
    }

    fn joins(&mut self) {
        self.own = false;
        send(
            json!({"type": "system", "subtype": "status", "status": "requesting", "user_message_uuids": [self.prompt]}),
        );
        self.takes();
    }

    fn words(&mut self, more: &str) -> Value {
        self.block(json!({"type": "text_delta", "text": more}))
    }

    fn thought(&mut self, more: &str) {
        let line = self.block(json!({"type": "thinking_delta", "thinking": more}));
        send(line);
    }

    fn notes(&mut self) {
        let line = |of: Value, id: &str, all: &[&str], none: Value| {
            let all: Vec<_> =
                all.iter().map(|it| json!({"type": "thinking", "thinking": it, "signature": "x"})).collect();
            let mut line = json!({"type": "assistant", "parent_tool_use_id": of, "uuid": id,
                "message": {"id": id, "role": "assistant", "content": all}});
            // It is left out when all of them are thoughts.
            if none != json!([]) {
                line["narration_block_indexes"] = none;
            }
            send(line);
        };
        self.message = 1;
        send(Self::event(json!({"type": "message_start", "message": {"id": "m1", "role": "assistant"}})));
        for (at, text, none) in [(0, "Which one?", json!([])), (1, "I look at the tests.", json!([0]))] {
            let block = json!({"type": "thinking", "thinking": "", "signature": ""});
            send(Self::event(json!({"type": "content_block_start", "index": at, "content_block": block})));
            let delta = json!({"type": "thinking_delta", "thinking": text});
            send(Self::event(json!({"type": "content_block_delta", "index": at, "delta": delta})));
            line(Value::Null, "m1", &[text], none);
            send(Self::event(json!({"type": "content_block_stop", "index": at})));
        }
        self.starts("c1", &Did::Read);
        self.ends("c1", &Did::Read);
        // One that never came in pieces, and one of a helper.
        line(Value::Null, "m2", &["Hm.", "They pass."], json!([1]));
        self.call("h1", "Agent", json!({"description": "Pear", "prompt": "Look at the pear."}));
        line("h1".into(), "m3", &["Where is it?", "I look in the bowl."], json!([1]));
        self.result("h1", "Ripe.", false, json!({}));
    }

    fn waits(&mut self, id: &str) {
        self.sent = true;
        self.call(id, "Agent", json!({"description": "Read the pages", "prompt": "Read all of them"}));
        send(json!({"type": "system", "subtype": "task_started", "task_id": "b7", "tool_use_id": id,
            "task_type": "local_agent", "is_backgrounded": false, "prompt": "Read all of them"}));
    }

    fn starts(&mut self, id: &str, did: &Did) {
        let file = env::current_dir().unwrap_or_default().join("src/lib.rs");
        match did {
            Did::Read => self.call(id, "Read", json!({"file_path": file})),
            Did::Test => self.call(id, "Bash", json!({"command": "cargo test", "description": "Run the tests"})),
            Did::Fail => self.call(id, "Bash", json!({"command": "false"})),
            Did::Edit => self.call(id, "Edit", json!({"file_path": file, "old_string": "a", "new_string": "b"})),
            Did::Color => self.call(id, "mcp__nova__color", json!({"word": "x"})),
        }
    }

    fn preview(&self) {
        send(json!({"type":"tool_progress","tool_name":"Bash","tool_use_id":"c1","elapsed_time_seconds":1}));
        send(json!({"type":"progress","toolUseID":"c1","data":{"type":"bash_progress","output":"compiling"}}));
    }

    fn ends(&mut self, id: &str, did: &Did) {
        match did {
            Did::Read => self.result(
                id,
                "1\tone",
                false,
                json!({"type": "text", "file": {"content": "one\ntwo\n", "numLines": 3}}),
            ),
            Did::Test => self.result(id, TESTS, false, json!({"stdout": TESTS, "stderr": ""})),
            Did::Fail => self.result(id, "Exit code 3\noh no", true, json!("Error: Exit code 3\noh no")),
            Did::Edit => {
                self.result(id, "updated", false, json!({"structuredPatch": [{"lines": [" a", "-b", "+c", "+d"]}]}))
            }
            Did::Color => self.result(id, "teal", false, json!([{"type": "text", "text": "teal"}])),
        }
    }

    fn writes(&mut self, pieces: u32) {
        let block = json!({"type": "tool_use", "id": "w1", "name": "Write", "input": {}});
        send(Self::event(json!({"type": "content_block_start", "index": 1, "content_block": block})));
        let mut whole = String::new();
        for more in long("file_path", pieces) {
            whole += &more;
            let delta = json!({"type": "input_json_delta", "partial_json": more});
            send(Self::event(json!({"type": "content_block_delta", "index": 1, "delta": delta})));
        }
        send(Self::event(json!({"type": "content_block_stop", "index": 1})));
        let input: Value = serde_json::from_str(&whole).expect("a whole input");
        let block = json!({"type": "tool_use", "id": "w1", "name": "Write", "input": input});
        send(json!({"type": "assistant", "parent_tool_use_id": null, "uuid": "w1", "session_id": "s1",
            "message": {"id": "m1", "role": "assistant", "content": [block]}}));
        self.result("w1", "File created successfully", false, json!({"type": "create", "structuredPatch": []}));
    }

    fn plan(&mut self, first: &str, second: &str) {
        let name = |state| match state {
            "done" => "completed",
            "now" => "in_progress",
            _ => "pending",
        };
        self.steps += 1;
        let todos = json!([{"content": "Look", "status": name(first)}, {"content": "Fix", "status": name(second)}]);
        let id = format!("t{}", self.steps);
        self.call(&id, "TodoWrite", json!({"todos": todos}));
        self.result(&id, "ok", false, json!({}));
    }

    fn choice(&mut self) {
        let questions =
            json!([{"question": "Tea or coffee?", "header": "Drink", "multiSelect": false, "options": options()}]);
        self.question = questions.clone();
        self.ask("q1", "AskUserQuestion", json!({"questions": questions}), true);
    }

    fn permission(&mut self, always: bool) {
        self.asks = true;
        self.ask("q2", "Bash", json!({"command": "rm x"}), always);
    }

    fn helper_asks(&mut self) {
        let says = |of: Value, id: &str, name: &str, input: Value| {
            let block = json!({"type": "tool_use", "id": id, "name": name, "input": input});
            send(json!({"type": "assistant", "parent_tool_use_id": of, "uuid": format!("u-{id}"), "session_id": "s1",
                "message": {"id": format!("m-{id}"), "role": "assistant", "model": "small", "content": [block]}}));
        };
        says(Value::Null, "call-a1", "Agent", json!({"description": "Pear", "prompt": "Look at the pear."}));
        send(json!({"type": "system", "subtype": "task_started", "task_id": "a1", "task_type": "local_agent",
            "tool_use_id": "call-a1", "prompt": "Look at the pear.", "is_backgrounded": false}));
        says("call-a1".into(), "h1", "Bash", json!({"command": "rm x"}));
        self.asks = true;
        send(json!({"type": "control_request", "request_id": "q2", "request": {"subtype": "can_use_tool",
            "tool_name": "Bash", "tool_use_id": "h1", "input": {"command": "rm x"}, "permission_suggestions": []}}));
    }

    fn uses(&mut self, what: &str) {
        if what == "a plan" {
            self.asks = true;
            return self.ask("q2", "ExitPlanMode", json!({"plan": "1. Look at the pear."}), false);
        }
        if let Some(command) = what.strip_prefix("command ") {
            return send(
                json!({"type": "control_request", "request_id": "hook0", "request": {"subtype": "hook_callback",
                "tool_use_id": "w0", "callback_id": self.hook, "input": {"hook_event_name": "PreToolUse", "tool_name": "Bash",
                "tool_input": {"command": command}}}}),
            );
        }
        let tool = |name: &str| match name {
            "chrome" => "mcp__claude-in-chrome__navigate",
            "playwright" => "mcp__Playwright__browser_navigate",
            "plugin" => "mcp__plugin_playwright_playwright__browser_click",
            "devtools" => "mcp__chrome-devtools__navigate_page",
            "chrome more" => "mcp__claude-in-chrome__computer",
            _ => "mcp__computer-use__screenshot",
        };
        let all = match what {
            "chrome twice" => vec!["chrome", "chrome more"],
            "chrome three" => vec!["chrome", "chrome more", "chrome"],
            _ => vec![what],
        };
        for (n, name) in all.into_iter().enumerate() {
            // Its pattern, as far as Nova uses it: words with anything between them.
            let fits = |one: &str| {
                let mut rest = tool(name);
                one.split(".*").all(|word| rest.split_once(word).map(|it| rest = it.1).is_some())
            };
            if !self.matches.split('|').any(fits) {
                panic!("nobody wants to know of {}", tool(name));
            }
            send(
                json!({"type": "control_request", "request_id": format!("hook{n}"), "request": {"subtype": "hook_callback",
                "tool_use_id": format!("w{n}"),
                "callback_id": self.outside, "input": {"hook_event_name": "PreToolUse", "tool_name": tool(name),
                "tool_input": {"url": format!("https://example.com{}", if n == 2 { "/other" } else { "" })}}}}),
            );
        }
    }

    fn browses(&mut self) {
        for (n, command) in ["open http://localhost:3000/shop", "npm run build"].iter().enumerate() {
            send(
                json!({"type": "control_request", "request_id": format!("hook{n}"), "request": {"subtype": "hook_callback",
                "tool_use_id": format!("w{n}"),
                "callback_id": self.hook, "input": {"hook_event_name": "PreToolUse", "tool_name": "Bash",
                "tool_input": {"command": command}}}}),
            );
        }
    }

    fn odd(&mut self) {
        send(json!({"type": "from_the_future", "event": [1, 2]}));
        send(json!({"type": "control_request", "request_id": "u1", "request": {"subtype": "from_the_future"}}));
    }

    fn queues(&mut self) {
        self.queued = true;
    }

    fn takes(&mut self) {
        self.queued = false;
        send(json!({"type": "user", "isReplay": true, "uuid": self.uuid, "message": {"role": "user", "content": []}}));
    }

    fn misses(&mut self) {}

    fn end(&mut self, how: End) {
        self.over(match how {
            End::Done => json!({}),
            End::Stopped => {
                json!({"subtype": "error_during_execution", "is_error": true, "terminal_reason": "aborted_tools"})
            }
            End::Failed(words) => {
                json!({"is_error": true, "result": words, "api_error_status": 500, "terminal_reason": "api_error"})
            }
            End::NoAnswer(mut says) => {
                (says["is_error"], says["terminal_reason"]) = (true.into(), "api_error".into());
                says
            }
            End::Limit => {
                let (kind, says) = reached();
                let mut info = json!({"status": "rejected", "resetsAt": 1_800_000_000});
                if !kind.is_empty() {
                    info["errorCode"] = kind.into();
                }
                send(json!({"type": "rate_limit_event", "rate_limit_info": info}));
                json!({"is_error": true, "result": says, "api_error_status": 429, "terminal_reason": "api_error"})
            }
        });
    }

    fn shortens(&mut self) {
        let little = self.used == 0;
        self.began();
        // It asks its model for the summary, so its plan can be at its end. It calls that no error.
        if self.no_plan {
            send(
                json!({"type": "rate_limit_event", "rate_limit_info": {"status": "rejected", "resetsAt": 1_800_000_000}}),
            );
            self.running = false;
            let says = "You've hit your session limit \u{b7} resets 3:45pm";
            return send(json!({"type": "result", "subtype": "success", "is_error": false, "result": says,
                "terminal_reason": "completed", "total_cost_usd": self.dollars, "usage": {}, "user_message_uuids": [self.prompt]}));
        }
        if !little {
            self.boundary("manual");
        }
        // This turn of its own asks no model, so it counts nothing.
        self.running = false;
        send(
            json!({"type": "result", "subtype": "success", "is_error": false, "result": if little { TOO_LITTLE } else { "" },
            "terminal_reason": "completed", "total_cost_usd": self.dollars, "usage": {}, "user_message_uuids": [self.prompt]}),
        );
    }

    fn was_full(&mut self) {
        let status = |it: Value| send(json!({"type": "system", "subtype": "status", "status": it, "session_id": "s1"}));
        status("compacting".into());
        self.boundary("auto");
        status(Value::Null);
    }

    fn ends_full(&mut self) {
        self.bounds("auto");
    }

    fn quick(&mut self) {
        self.over(json!({}));
    }

    fn refuse(&mut self) {
        // It does not even say whose end it is.
        self.over(
            json!({"is_error": true, "result": "not now", "terminal_reason": "api_error", "user_message_uuids": null}),
        );
    }

    fn names(&self) -> (&str, Value, Value) {
        ("s1", self.uuid.clone(), Value::Null)
    }

    fn skills(&self) -> Vec<std::path::PathBuf> {
        let dir = self.after("--plugin-dir");
        if dir.is_empty() {
            return vec![];
        }
        let plugin = std::path::Path::new(dir);
        std::fs::write("plugin-path", dir).expect("record the temporary plugin path");
        std::fs::read_dir(plugin.join("skills"))
            .expect("the plugin's skills")
            .map(|entry| {
                let file = entry.expect("a skill folder").path().join("SKILL.md");
                let wrapper = std::fs::read_to_string(file).expect("the skill pointer");
                serde_json::from_str(wrapper.lines().last().expect("a pointer")).expect("a quoted file name")
            })
            .collect()
    }

    fn rights(&self) -> String {
        let own = self.after("--allowedTools");
        let files = if own.split(',').any(|it| it == "Edit(/**)") { " files" } else { "" };
        format!("{}{files} no={}", self.mode, self.after("--disallowedTools"))
    }

    fn about(&self) -> String {
        let tools: Value = serde_json::from_str(self.after("--mcp-config")).unwrap_or_default();
        let tools = &tools["mcpServers"]["nova"];
        // It fills in what it has in its own environment, as the real one does.
        let proof = tools["env"]["NOVA_PROOF"].as_str().and_then(|v| v.strip_prefix("${")?.strip_suffix('}'));
        let proof = proof.and_then(|name| std::env::var(name).ok()).unwrap_or_default();
        format!(
            "about={} tools={} {} {proof} model={} effort={} resume={}",
            self.after("--append-system-prompt"),
            tools["command"].as_str().unwrap_or(""),
            tools["args"][0].as_str().unwrap_or(""),
            self.model,
            self.effort,
            if self.args.iter().any(|it| it == "--fork-session") {
                let place = Some(self.after("--resume-session-at")).filter(|it| !it.is_empty());
                let place = place.map_or_else(String::new, |it| format!(" at {it}"));
                format!("copy of {}{place}", self.after("--resume"))
            } else {
                self.after("--resume").into()
            },
        )
    }
}

/// As it says that since 2.1: the words around it are for itself alone.
const SUMMED: &str = "This session is being continued from a previous conversation that ran out of context. The summary below \
                      covers the earlier portion of the conversation.\n\nThey said hello.\n\nIf you need specific details \
                      from before compaction (like exact code snippets, error messages, or content you generated), read the \
                      full transcript at: /home/somebody/.claude/projects/shop/s1.jsonl";
