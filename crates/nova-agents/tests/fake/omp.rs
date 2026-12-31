//! Speaks like `omp --mode rpc-ui`.

#[path = "common.rs"]
mod common;
use base64::Engine;
use common::*;
use serde_json::{Value, json};
use std::{collections::BTreeMap, env, fs, path::Path};

struct Omp {
    args: Vec<String>,
    start: String,
    resume: String,
    /// Whose model it is.
    whose: String,
    model: String,
    effort: String,
    message: u32,
    running: bool,
    /// The turn is one that nobody asked for.
    own: bool,
    prompt: Value,
    text: String,
    /// What the helper was told last.
    told: String,
    /// What it was asked and has not answered yet.
    kept: Vec<Value>,
    queue: Vec<String>,
    asked: bool,
    updates: bool,
    /// It asked in one of its other ways.
    plain: bool,
    counts: bool,
    priced: bool,
    used: u64,
    /// So often it does not end its helper, and so often it asks for its browser once more.
    no: u32,
    again: u32,
    /// Asked to make its memory shorter.
    compact: Value,
}

/// Where it is told that models of this computer are.
fn surroundings() -> BTreeMap<String, String> {
    let is = |name: &str| ["OLLAMA_", "LLAMA_CPP_", "LM_STUDIO_"].iter().any(|it| name.starts_with(it));
    env::vars().filter(|(name, _)| is(name)).collect()
}

fn reached() -> String {
    let all = surroundings();
    if all.is_empty() { String::new() } else { format!("\n{}", json!(all)) }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().is_some_and(|it| it == "-p") {
        if let Some(model) = args.iter().find_map(|it| it.strip_prefix("--model=")).filter(|it| !pays(it)) {
            eprintln!("No API key found for {}.", model.split('/').next().unwrap());
            std::process::exit(1);
        }
        let says = answer();
        return send(json!({"type": "message_end", "message": {"role": "assistant", "stopReason": "stop",
            "content": [{"type": "text", "text": format!("{says}{}", reached())}], "usage": {"input": 9, "output": 1}}}));
    }
    let words: Vec<&str> = args.iter().map(String::as_str).collect();
    match words[..] {
        ["usage", "--json"] => return println!("{}", limits()),
<<<<<<< the-base
        ["models", "--json"] => return println!("{}", json!({"models": models()})),
||||||| d0ad81d337
        ["models", "--json"] => return println!("{}", json!({"models": models()})),
        ["config", "get", "disabledProviders", "--json"] => {
            let off = fs::read_to_string("off").unwrap_or_else(|_| "[]".into());
            return println!("{{\"key\": \"disabledProviders\", \"value\": {off}, \"type\": \"array\"}}");
        }
=======
        ["models", "--json"] | ["models", "--kind", "all", "--json"] => {
            if words.len() == 4 && Path::new("no-models").exists() || Path::new("no-models-at-all").exists() {
                return eprintln!("Error: unknown flag");
            }
            return println!("{}", json!({"models": models()}));
        }
        ["config", "get", "disabledProviders", "--json"] => {
            let off = fs::read_to_string("off").unwrap_or_else(|_| "[]".into());
            return println!("{{\"key\": \"disabledProviders\", \"value\": {off}, \"type\": \"array\"}}");
        }
>>>>>>> as-it-was
        _ => {}
    }
    let start = start();
    let mut omp = Omp {
        args,
        start,
        resume: String::new(),
        whose: "ollama".into(),
        model: "small".into(),
        effort: "low".into(),
        message: 0,
        running: false,
        own: false,
        prompt: Value::Null,
        text: String::new(),
        told: String::new(),
        kept: vec![],
        queue: vec![],
        asked: false,
        updates: false,
        plain: false,
        counts: true,
        priced: true,
        used: 0,
        no: 0,
        again: 0,
        compact: Value::Null,
    };
    if omp.settings()["retry"].is_null() {
        eprintln!("Error: the settings for this run are not there");
        std::process::exit(1);
    }
    if let Some(model) = omp.after("--model") {
        omp.model = model.rsplit('/').next().unwrap_or_default().into();
    }
    omp.effort = omp.after("--thinking").unwrap_or(omp.effort);
    if told().is_some() && omp.after("--model").is_none() {
        let all = models();
        let Some(first) = all.as_array().and_then(|all| all.first()) else {
            eprintln!("No default model selected. Use /login, set an API key environment variable, or select one.");
            std::process::exit(1);
        };
        (omp.whose, omp.model) = (first["provider"].as_str().unwrap().into(), first["id"].as_str().unwrap().into());
    }
    send(json!({"type": "ready", "protocolVersion": 1, "supportedProtocolVersions": [1, 2]}));
    // As it says it by itself, before anybody asks.
    let one = |name: &str| json!({"name": name, "description": "Look at a pull request", "source": "builtin"});
    let all = ["model", "move", "mcp", "computer", "login", "review"].map(one);
    send(json!({"type": "available_commands_update", "commands": all}));
    run(omp);
}

/// Beside the numbers stands who is signed in, which nobody may keep.
fn limits() -> Value {
    let limit = |label: &str, days: u64, used: f64, tier: Value| {
        json!({"label": label, "scope": {"tier": tier}, "status": "ok", "amount": {"usedFraction": used, "unit": "percent"},
            "window": {"durationMs": days * 86_400_000, "resetsAt": 1_798_365_600_000_i64}})
    };
    let limits = [limit("Claude 7 Day", 7, 1.0, Value::Null), limit("Claude 7 Day (Fable)", 7, 0.25, "fable".into())];
    let week = [limit("ChatGPT 7 Day", 7, 0.0, Value::Null)];
    let who = |more: Value| {
        let mut it = json!({"email": "someone@example.com", "accountId": "account-1", "orgId": "org-1"});
        it.as_object_mut().unwrap().append(&mut more.as_object().unwrap().clone());
        it
    };
    json!({"reports": [
        {"provider": "anthropic", "limits": limits, "metadata": who(json!({"subscriptionPlan": "Max 5x"}))},
        {"provider": "openai-codex", "limits": week, "metadata": who(json!({"planType": "plus", "orgId": "org-2"}))}]})
}

fn beside_it(name: &str) -> Option<String> {
    fs::read_to_string(env::current_exe().ok()?.with_file_name(name)).ok()
}

/// What it finds in its environment or in a file `.env`, and may use. A blank word is there, so no file takes its place, and
/// it is no key. As it starts it runs each file that it was given, and finds no more what that takes out.
fn keys(all: &Value) -> Vec<String> {
    let blank = |name: &str| env::var(name).is_ok_and(|it| !it.is_empty() && it.trim().is_empty());
    let runs = env::args().filter_map(|arg| fs::read_to_string(arg.strip_prefix("--extension=")?).ok());
    let runs: String = runs.collect();
    let all = all.as_array().into_iter().flatten().filter_map(Value::as_str);
    all.filter(|name| !blank(name) && !runs.contains(&format!("\"{name}\""))).map(Into::into).collect()
}

/// What one switched off there, or for this one run.
fn without() -> Value {
    let file = env::args().find_map(|arg| fs::read_to_string(arg.strip_prefix("--config=")?).ok());
    let all: Value = file.and_then(|it| serde_json::from_str(&it).ok()).unwrap_or_default();
    all["disabledProviders"].clone()
}

/// Whom somebody signed in to there, and which keys lie around. Nothing: it has every model.
fn told() -> Option<Value> {
    serde_json::from_str(&beside_it("keys")?).ok()
}

/// Its word for the key of each. SuperGrok borrows that of xAI, and that is not in its list.
fn word(who: &str) -> &'static str {
    match who {
        "anthropic" => "ANTHROPIC_API_KEY",
        "google" => "GEMINI_API_KEY",
        "openrouter" => "OPENROUTER_API_KEY",
        "xai" | "xai-oauth" => "XAI_API_KEY",
        _ => "",
    }
}

/// Whether it has anything that this model could go by.
fn pays(model: &str) -> bool {
    let (Some(told), Some((who, _))) = (told(), model.split_once('/')) else { return true };
    told["own"].as_array().unwrap().iter().any(|it| it == who) || keys(&told["keys"]).iter().any(|it| it == word(who))
}

/// Whom it has a model of. Who has a key comes first, also when somebody is signed in to another one, as with the real one.
fn models() -> Value {
    let all = every_model();
    let Some(told) = told() else { return all };
    let by = |who: &Value| word(who.as_str().unwrap_or_default());
    let (keys, without) = (keys(&told["keys"]), without());
    let off = |model: &&Value| without.as_array().is_some_and(|off| off.contains(&model["provider"]));
    let of = |model: &&Value| keys.iter().any(|key| key == by(&model["provider"]));
    let signed_in = |model: &&Value| told["own"].as_array().is_some_and(|own| own.contains(&model["provider"]));
    let all: Vec<_> = all.as_array().unwrap().iter().filter(|it| !off(it)).collect();
    all.iter().copied().filter(of).chain(all.iter().copied().filter(|it| signed_in(it) && !of(it))).cloned().collect()
}

fn every_model() -> Value {
    let model = |who: &str, id: &str, name: &str| json!({"provider": who, "id": id, "name": name, "kind": "chat", "thinking": ["low", "high"], "contextWindow": 1000});
    let mut small = model("ollama", "small", "Small");
    small["thinking"] = Value::Null;
    let mut draws = model("openai", "draws", "Draws");
    draws["kind"] = "image".into();
    json!([
        model("ollama", "big", "Big"),
        small,
        draws,
        model("openrouter", "twin", "Twin"),
        model("deepseek", "twin", "Twin"),
        // Plans, and one that nobody knows.
        model("anthropic", "claude", "Claude Opus"),
        model("openai-codex", "gpt", "GPT"),
        model("google", "gemini", "Gemini"),
        model("from-the-future", "new", "New"),
    ])
}

fn event(kind: &str, mut more: Value) -> Value {
    more["type"] = kind.into();
    more
}

impl Omp {
    fn after(&self, name: &str) -> Option<String> {
        self.args.iter().find_map(|arg| arg.strip_prefix(name)?.strip_prefix('=').map(Into::into))
    }

    fn settings(&self) -> Value {
        let text = self.after("--config").and_then(|file| fs::read_to_string(file).ok()).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn reply(line: &Value, data: Value) {
        send(json!({"id": line["id"], "type": "response", "command": line["type"], "success": true, "data": data}));
    }

    fn fail(line: &Value, error: &str) {
        send(json!({"id": line["id"], "type": "response", "command": line["type"], "success": false, "error": error}));
    }

    fn update(&mut self, more: Value) -> Value {
        event(
            "message_update",
            json!({"messageId": format!("m{}", self.message), "assistantMessageEvent": more,
            "message": {"role": "assistant"}}),
        )
    }

    fn person(&mut self, text: &str, steering: bool) {
        self.message += 1;
        let message = json!({"role": "user", "content": [{"type": "text", "text": text}], "attribution": "user", "steering": steering});
        send(event("message_start", json!({"messageId": format!("m{}", self.message), "message": message})));
        self.message += 1;
    }

    fn starts_with(&mut self) {
        send(event("agent_start", json!({})));
        self.running = true;
    }

    fn ask(&mut self, method: &str, more: Value) {
        self.asked = true;
        let mut line = event("extension_ui_request", more);
        (line["id"], line["method"]) = ("q1".into(), method.into());
        send(line);
    }

    /// The end of a run, and of the prompt that was in it.
    fn over(&mut self, status: &str, error: Value) {
        self.running = false;
        self.used = USED;
        let stop = match status {
            "completed" => "stop",
            other => other,
        };
        let usage = json!({"input": 6, "output": 3, "cacheRead": 40, "cacheWrite": 4, "totalTokens": 53,
            "cost": {"total": 0.125}});
        let mut last = usage.clone();
        (last["input"], last["output"], last["cacheRead"], last["cacheWrite"]) =
            (0.into(), 2.into(), 50.into(), 0.into());
        (last["totalTokens"], last["reasoningTokens"]) = (105.into(), 2.into());
        for mut usage in [usage, last] {
            if !self.counts {
                usage["tokensMissing"] = true.into();
            }
            if !self.priced {
                usage["cost"]["total"] = 0.into();
            }
            let message = json!({"role": "assistant", "content": [], "stopReason": stop, "errorMessage": error["message"],
                "provider": "ollama", "model": self.model, "usage": usage});
            send(event("message_end", json!({"messageId": format!("m{}", self.message), "message": message})));
        }
        send(event("agent_end", json!({"messages": [], "isTerminal": true, "yielded": true})));
        if std::mem::take(&mut self.own) {
            send(event("session_settled", json!({})));
        } else {
            self.result(status, error);
        }
    }

    fn result(&self, status: &str, error: Value) {
        let mut line = event(
            "prompt_result",
            json!({"id": self.prompt, "agentInvoked": true, "status": status,
            "sessionSettled": !Path::new("left").exists()}),
        );
        if !error.is_null() {
            line["error"] = error;
        }
        send(line);
    }

    fn helper(id: &str, status: &str, more: Value) {
        let mut about = json!({"id": id, "agent": "task", "agentSource": "bundled", "status": status, "index": 0,
            "parentToolCallId": "h1"});
        more.as_object().into_iter().flatten().for_each(|(name, value)| about[name] = value.clone());
        send(json!({"type": "subagent_lifecycle", "payload": about}));
    }

    fn costs(id: &str, dollars: f64) {
        send(json!({"type": "subagent_progress", "payload": {"index": 0, "agent": "task", "agentSource": "bundled",
            "task": "x", "progress": {"id": id, "cost": dollars}}}));
    }

    /// Its helper hears the person. The rest of the prompt says how it answers.
    fn listens(&self) -> bool {
        self.text.starts_with("listens")
    }

    /// The person speaks to its helper.
    fn hears(&mut self, line: Value) {
        let how = self.text.strip_prefix("listens ").unwrap_or_default().to_owned();
        // It has the first words, and answers with the second.
        if how == "slowly" && self.kept.is_empty() {
            return self.kept.push(line);
        }
        self.told = line["message"].as_str().unwrap_or_default().into();
        let kept = std::mem::take(&mut self.kept);
        match &*how {
            "late" => self.kept.push(line),
            // Nobody hears whether it had them.
            "and ends" => std::process::exit(0),
            // It says neither yes nor no.
            "oddly" => send(json!({"id": line["id"], "type": "response", "command": "steer_subagent"})),
            "refuses" => {
                Self::fail(&line, "Subagent not running");
                kept.iter().for_each(|it| self.talk_of_a_helper(it));
            }
            "early" => {
                kept.iter().for_each(|it| self.talk_of_a_helper(it));
                Self::reply(&line, Value::Null);
            }
            _ => kept.iter().chain([&line]).for_each(|it| Self::reply(it, Value::Null)),
        }
        Self::costs("Fox", 0.0);
    }

    /// The talk of a helper, as far as it goes: it ends while its last words are asked for.
    fn talk_of_a_helper(&mut self, line: &Value) {
        let from = line["fromByte"].as_u64().unwrap_or(0);
        let says =
            |content: Value| json!({"role": "assistant", "provider": "ollama", "model": "tiny", "content": content});
        let ls = json!({"type": "toolCall", "id": "l1", "name": "bash", "arguments": {"command": "ls"},
            "intent": "Counting: the files"});
        let messages = match from {
            0 if self.listens() => json!([{"role": "user", "content": "Count the files."}]),
            10 if self.listens() && !self.told.is_empty() => {
                json!([{"role": "user", "content": self.told}, says(json!([{"type": "text", "text": "Without it."}]))])
            }
            0 if self.text.starts_with("sends") => json!([{"role": "user", "content": "Look at the pear."}]),
            _ if self.text != "peek" => json!([]),
            0 => json!([{"role": "user", "content": "Count the files."},
                says(json!([{"type": "thinking", "thinking": "easy"}, {"type": "text", "text": "I count."}, ls]))]),
            10 => json!([{"role": "toolResult", "toolCallId": "l1", "toolName": "bash", "isError": false,
                "content": [{"type": "text", "text": "a b c"}], "details": {"exitCode": 0}},
                says(json!([{"type": "text", "text": "Three."}]))]),
            _ => json!([]),
        };
        let next = if messages == json!([]) { from } else { from + 10 };
        Self::reply(line, json!({"fromByte": from, "nextByte": next, "messages": messages}));
        if self.listens() && (from, next) == (10, 20) {
            Self::helper("Fox", "completed", json!({"description": "Count"}));
            Self::came("h1", "task", "done", json!({"results": []}), false);
            self.over("completed", Value::Null);
            // It ends and never said that it took the words.
            if !self.kept.is_empty() {
                std::process::exit(0);
            }
        }
        if self.text == "peek" && from == 0 {
            Self::costs("Fox", 0.0);
            Self::helper("Fox", "completed", json!({"description": "Count"}));
        } else if self.text == "peek" && from == 20 {
            Self::came("h1", "task", "done", json!({"results": []}), false);
            self.over("completed", Value::Null);
        }
    }

    /// Whole turns that no other program has.
    fn only_here(&mut self) -> bool {
        let (helper, costs) = (Self::helper, Self::costs);
        let ask = |method: &str, more: Value| {
            let mut line = event("extension_ui_request", more);
            (line["id"], line["method"]) = ("o1".into(), method.into());
            send(line);
        };
        match &*self.text.clone() {
            "progress" => {
                self.began();
                self.starts("c1", &Did::Test);
                if self.updates {
                    let result = json!({"content": [{"type": "text", "text": "start\n\u{1b}[32mbuilding\u{1b}[0m\n"}]});
                    let update = |id| {
                        event(
                            "tool_execution_update",
                            json!({"toolCallId": id, "toolName": "bash", "partialResult": result}),
                        )
                    };
                    send(update("unknown"));
                    send(update("c1"));
                    send(update("c1"));
                }
                self.ends("c1", &Did::Test);
            }
<<<<<<< the-base
            "settings" | "place" | "arguments" | "blank words" => {
||||||| d0ad81d337
            "settings" | "place" | "arguments" => {
=======
            "settings" | "place" | "arguments" | "surroundings" => {
>>>>>>> as-it-was
                self.began();
                let said = match &*self.text {
                    "blank words" => {
                        let blank = env::vars().filter(|(_, it)| !it.is_empty() && it.trim().is_empty());
                        format!("{:?}", blank.map(|it| it.0).collect::<Vec<_>>())
                    }
                    "place" => self.after("--config").unwrap_or_default(),
                    "settings" => self.settings().to_string(),
                    "surroundings" => json!(surroundings()).to_string(),
                    _ => self.args.join("\n"),
                };
                let line = self.words(&format!("you said {} {said}", self.text));
                send(line);
            }
            "uncounted" => {
                self.began();
                self.counts = false;
            }
            "unpriced" => {
                self.began();
                (self.counts, self.priced) = (true, false);
            }
            "whole" => {
                self.began();
                let message = json!({"role": "assistant", "content": [{"type": "text", "text": "all at once"}]});
                send(event("message_end", json!({"messageId": "w1", "message": message})));
            }
            it if it == "peek" || it.starts_with("listens") => {
                self.began();
                self.call("h1", "task", json!({"tasks": []}));
                helper("Fox", "started", json!({"description": "Count"}));
                return true;
            }
            "helpers" => {
                self.began();
                self.leaves(1);
                self.call("h1", "task", json!({"tasks": []}));
                helper("Fox", "started", json!({"description": "Look for the bug"}));
                helper("Owl", "started", json!({}));
                costs("Fox", 0.375);
                helper("Fox", "completed", json!({"description": "Look for the bug"}));
                helper("Owl", "failed", json!({}));
                let result = |id: &str, dollars: f64| json!({"id": id, "usage": {"cost": {"total": dollars}}});
                Self::came("h1", "task", "done", json!({"results": [result("Fox", 0.5), result("Owl", 0.25)]}), false);
                helper("Bat", "started", json!({"description": "Watch the build", "detached": true}));
                costs("Bat", 1.0);
                self.over("completed", Value::Null);
                costs("Bat", 1.5);
                helper("Bat", "completed", json!({"description": "Watch the build", "detached": true}));
                self.leaves(0);
                self.wakes();
                let line = self.words("over");
                send(line);
            }
            // `wants write {"path": ...}`: what it asks with `always-ask`, once the call is whole.
            wants if wants.starts_with("wants ") => {
                self.began();
                self.plain = true;
                let (name, input) = wants["wants ".len()..].split_once(' ').expect("a tool and its input");
                let input: Value = serde_json::from_str(input).expect("JSON");
                let call = json!({"type": "toolcall_end", "contentIndex": 1,
                    "toolCall": {"type": "toolCall", "id": "w1", "name": name, "arguments": input}});
                let call = self.update(call);
                send(call);
                ask(
                    "select",
                    json!({"title": format!("Allow tool: {name}"), "approval": true, "toolCallId": "w1",
                        "options": ["Approve", "Deny"]}),
                );
                return true;
            }
            "browser" => {
                self.began();
                (self.plain, self.again) = (true, 1);
                self.asks_for_its_browser();
                return true;
            }
            // Goes over to another model in the middle of its work.
            "/prewalk" => {
                self.began();
                self.model = "small".into();
            }
            "unsaved" => {
                self.began();
                let words = "Session persistence failed: no space left";
                send(event("notice", json!({"level": "error", "message": words, "source": "session-persistence"})));
            }
            // Works on behind its answer, and speaks when it is through.
            "/compact soft keep the names" => {
                self.quick();
                send(json!({"type": "command_output", "text": "Soft-compacted. Tokens: 900 -> 300 (saved 600)."}));
                return true;
            }
            "/handoff" => {
                self.quick();
                return true;
            }
            "/context" => {
                send(json!({"type": "command_output", "text": "The memory is small."}));
                self.quick();
                return true;
            }
            "select" | "confirm" | "input" | "secret" => {
                self.began();
                self.plain = true;
                match &*self.text {
                    "select" => ask(
                        "select",
                        json!({"title": "Which?", "options": ["a", "b"], "optionDetails": [{"description": "one"}, {}]}),
                    ),
                    "confirm" => ask("confirm", json!({"title": "Sure", "message": "Go on?"})),
                    "input" => ask("input", json!({"title": "Name?", "placeholder": "yours"})),
                    _ => ask("input", json!({"title": "Password?", "secret": true})),
                }
                return true;
            }
            _ => return false,
        }
        self.over("completed", Value::Null);
        true
    }

    fn asks_for_a_command(&mut self, command: &str) {
        self.asked = true;
        self.call("s1", "bash", json!({"command": command}));
        send(event(
            "extension_ui_request",
            json!({"id": "s1", "method": "select", "title": "Allow bash?", "approval": true, "toolCallId": "s1",
                "options": ["Approve", "Deny"]}),
        ));
    }

    /// The question of the real one (19.9.0). It begins the plan, in twelve lines at most, and names the file with all of it.
    fn asks_about_its_plan(&mut self, lost: bool) {
        self.plain = true;
        let file = env::current_dir().expect("its folder").join("PLAN.md");
        let all = format!("# Plan\n{}", (1..=20).map(|n| format!("{n}. Step\n")).collect::<String>());
        if !lost {
            fs::write(&file, &all).expect("its plan");
        }
        let begins = all.lines().take(12).collect::<Vec<_>>().join("\n");
        send(event(
            "extension_ui_request",
            json!({"id": "plan", "method": "select", "approval": true, "options": ["Approve and execute", "Refine plan"],
                "title": format!("Approve plan \"Cache\" and start implementation?\n\n{begins}\n…"), "planFilePath": file}),
        ));
    }

    fn asks_for_its_browser(&mut self) {
        // In `write` it asks before all that runs something, its browser too (its `docs/approval-mode.md`).
        let yolo = self.after("--approval-mode").as_deref() == Some("yolo");
        if yolo && self.settings()["tools"]["approval"]["browser"] != "prompt" {
            let more = self.words("nobody was asked");
            send(more);
            return self.over("completed", Value::Null);
        }
        let id = format!("b{}", self.again);
        // The real one (19.8.8) opens it out of a piece of code: the call that asks has begun nowhere, and names the one it is in.
        self.call(&id, "eval", json!({"language": "js", "code": "await browser.open('https://example.com')"}));
        let inner = format!("prelude-browser-0c5e-{}", self.again);
        // One that was set to ask offers no yes for the session.
        send(event(
            "extension_ui_request",
            json!({"id": id, "method": "select", "title": "Allow tool: browser", "approval": true, "toolCallId": inner,
                "parentToolCallId": id, "options": ["Approve", "Deny"]}),
        ));
    }

    fn call(&mut self, id: &str, name: &str, args: Value) {
        let block = json!({"type": "toolCall", "id": id, "name": name, "arguments": {}});
        send(self.update(json!({"type": "toolcall_start", "contentIndex": 1, "block": block})));
        let mut began = json!({"toolCallId": id, "toolName": name, "args": args});
        // It takes the reason out of what the tool gets, and gives none unless it was told to.
        if self.settings()["tools"]["intentTracing"] == true {
            began["intent"] = "Checking the till: all of it".into();
        }
        send(event("tool_execution_start", began));
    }

    fn came(id: &str, name: &str, text: &str, details: Value, failed: bool) {
        send(event(
            "tool_execution_end",
            json!({"toolCallId": id, "toolName": name, "isError": failed,
            "result": {"content": [{"type": "text", "text": text}], "details": details}}),
        ));
    }
}

/// As it sends a line that is too long, but with a much smaller measure.
fn in_pieces(line: &Value) {
    let line = line.to_string();
    let pieces: Vec<&[u8]> = line.as_bytes().chunks(50).collect();
    for (at, piece) in pieces.iter().enumerate() {
        send(json!({"type": "rpc_chunk", "chunkId": "rpc-1", "index": at, "count": pieces.len(),
            "byteLength": line.len(), "data": base64::prelude::BASE64_STANDARD.encode(piece)}));
    }
}

impl Fake for Omp {
    fn hear(&mut self, line: Value) -> Option<In> {
        match line["type"].as_str()? {
            "set_event_filter" => {
                self.updates = line["events"].as_array()?.iter().any(|kind| kind == "tool_execution_update");
                Self::reply(&line, json!({}));
            }
            "get_state" => {
                let model = json!({"provider": self.whose, "id": self.model, "contextWindow": 1000});
                let data = json!({"sessionId": if self.resume.is_empty() { "s1" } else { &self.resume }, "model": model,
                    "systemPrompt": "ż".repeat(500),
                    "contextUsage": {"tokens": self.used, "contextWindow": 1000, "percent": self.used as f64 / 10.0}});
                in_pieces(
                    &json!({"id": line["id"], "type": "response", "command": "get_state", "success": true, "data": data}),
                );
            }
            "get_login_providers" => {
                let one = |id: &str, so: bool| json!({"id": id, "name": id, "available": true, "authenticated": so});
                let all = ["anthropic", "openai-codex", "google", "openrouter", "stencil"];
                let has = |id: &str| models().as_array().unwrap().iter().any(|it| it["provider"] == id);
                Self::reply(&line, json!({"providers": all.map(|id| one(id, has(id)))}));
            }
            "get_logout_accounts" => {
                let own = told().is_none_or(|it| it["own"].as_array().unwrap().contains(&line["providerId"]));
                let account = json!([{"credentialId": 1, "provider": line["providerId"], "type": "oauth"}]);
                Self::reply(&line, json!({"accounts": if own { account } else { json!([]) }}));
            }
            "switch_session" if self.start == "lost" => Self::fail(&line, "Session \"s1\" not found"),
            "switch_session" if self.start == "elsewhere" => Self::reply(&line, json!({"cancelled": true})),
            "switch_session" => {
                self.resume = line["sessionId"].as_str()?.into();
                Self::reply(&line, json!({"cancelled": false}));
            }
            "set_model" => {
<<<<<<< the-base
                let has = |it: &Value| it["provider"] == line["provider"] && it["id"] == line["modelId"];
                if !["slow"].contains(&line["modelId"].as_str()?) && !models().as_array()?.iter().any(has) {
||||||| d0ad81d337
                let who = &line["provider"];
                if self.settings()["disabledProviders"].as_array()?.contains(who)
                    || who != "ollama"
                    || line["modelId"] == "gone"
                {
=======
                let who = &line["provider"];
                if self.settings()["disabledProviders"].as_array()?.contains(who)
                    || !["ollama", "llama.cpp", "lm-studio"].iter().any(|it| who == it)
                    || line["modelId"] == "gone"
                {
>>>>>>> as-it-was
                    Self::fail(&line, "Model not found");
                    return None;
                }
                self.model = line["modelId"].as_str()?.into();
                if self.model == "slow" {
                    std::thread::sleep(std::time::Duration::from_millis(300));
                }
                self.effort = line["thinkingLevel"].as_str().unwrap_or("").into();
<<<<<<< the-base
                Self::reply(&line, json!({"provider": line["provider"], "id": self.model, "contextWindow": 1000}));
||||||| d0ad81d337
                Self::reply(&line, json!({"provider": "ollama", "id": self.model, "contextWindow": 1000}));
=======
                Self::reply(&line, json!({"provider": who, "id": self.model, "contextWindow": 1000}));
>>>>>>> as-it-was
            }
            "set_thinking_level" => {
                self.effort = line["level"].as_str()?.into();
                Self::reply(&line, Value::Null);
            }
            "prompt" => {
                (self.prompt, self.text) = (line["id"].clone(), line["message"].as_str()?.into());
                if self.text == "refuse" {
                    Self::fail(&line, "not now");
                    self.result("error", json!({"message": "not now", "retryable": false}));
                } else if self.text != "quick" && !self.own {
                    send(json!({"id": line["id"], "type": "response", "command": "prompt", "success": true}));
                    if self.only_here() {
                        return None;
                    }
                }
                return Some(In::Say(self.text.clone()));
            }
            "compact" => {
                self.compact = line;
                return Some(In::Shorten);
            }
            "steer" => {
                let text = line["message"].as_str()?.to_owned();
                self.queue.push(text.clone());
                Self::reply(&line, Value::Null);
                return Some(In::Steer(text));
            }
            "remove_queued_message" if Path::new("no-back").exists() => Self::fail(&line, "not now"),
            "remove_queued_message" => {
                let at = self.queue.iter().position(|text| line["message"] == text.as_str());
                at.map(|at| self.queue.remove(at));
                Self::reply(&line, json!({"removed": at.is_some()}));
            }
            "abort_and_restore_queue" => {
                let queue: Vec<Value> = self.queue.drain(..).map(|text| json!({"text": text})).collect();
                Self::reply(&line, json!({"steering": queue, "followUp": []}));
                return self.running.then_some(In::Stop);
            }
            "extension_ui_response" if self.plain => {
                self.plain = false;
                let name = ["value", "confirmed", "cancelled"].into_iter().find(|name| !line[*name].is_null())?;
                let more =
                    self.words(&format!("{name}={}", line[name].as_str().map_or(line[name].to_string(), Into::into)));
                send(more);
                if self.again > 0 {
                    self.again -= 1;
                    self.plain = true;
                    self.asks_for_its_browser();
                } else {
                    self.over("completed", Value::Null);
                }
            }
            "extension_ui_response" => {
                if !std::mem::take(&mut self.asked) {
                    return Some(In::Refused);
                }
                return Some(In::Answer(match line["value"].as_str() {
                    Some("Approve") => "allowed".into(),
                    Some("Approve `bash` for this session") => "always".into(),
                    Some("Deny") => "denied".into(),
                    _ => "cancelled".into(),
                }));
            }
            "cancel_subagent" if self.no > 0 => {
                self.no -= 1;
                Self::fail(&line, "not now");
            }
            "cancel_subagent" => {
                Self::reply(&line, json!({"cancelled": true}));
                Self::helper("job", "aborted", json!({"description": "Pear"}));
                Self::came("h1", "task", "done", json!({"results": []}), false);
                return Some(In::Answer(String::new()));
            }
            "steer_subagent" if line["subagentId"] != "Fox" => Self::fail(&line, "Subagent not running"),
            "steer_subagent" => self.hears(line),
            // Its first words are read only once the person has spoken.
            "get_subagent_messages"
                if self.told.is_empty() && matches!(&*self.text, "listens refuses" | "listens early") =>
            {
                self.kept.push(line);
            }
            "get_subagent_messages" => self.talk_of_a_helper(&line),
            _ => Self::reply(&line, Value::Null),
        }
        None
    }

    fn began(&mut self) {
        self.starts_with();
        let text = self.text.clone();
        self.person(&text, false);
    }

    fn sends(&mut self, no: u32) {
        self.no = no;
        self.call("h1", "task", json!({"tasks": []}));
        Self::helper("job", "started", json!({"description": "Pear"}));
    }

    fn wakes(&mut self) {
        self.own = true;
        self.starts_with();
    }

    fn leaves(&mut self, count: usize) {
        if count > 0 {
            _ = fs::write("left", "");
        } else {
            _ = fs::remove_file("left");
        }
    }

    fn joins(&mut self) {
        self.own = false;
        send(json!({"id": self.prompt, "type": "response", "command": "prompt", "success": true}));
        let text = self.text.clone();
        self.person(&text, false);
    }

    fn shortens(&mut self) {
        let asked = self.compact.take();
        if self.used == 0 {
            return Self::fail(&asked, TOO_LITTLE);
        }
        self.used = SHORT;
        Self::reply(&asked, json!({"summary": "They said hello.", "firstKeptEntryId": "e1", "tokensBefore": USED}));
    }

    fn was_full(&mut self) {
        // One that was called off is none.
        send(event("auto_compaction_start", json!({"reason": "threshold", "action": "compact"})));
        send(event("auto_compaction_end", json!({"action": "compact", "aborted": true, "willRetry": false})));
        self.used = SHORT;
        let result = json!({"summary": "They said hello.", "firstKeptEntryId": "e1", "tokensBefore": USED});
        send(event("auto_compaction_start", json!({"reason": "threshold", "action": "compact"})));
        send(event(
            "auto_compaction_end",
            json!({"action": "compact", "aborted": false, "willRetry": false, "result": result}),
        ));
    }

    fn drops(&mut self) -> bool {
        // What was not in a turn yet goes with the turn that was stopped.
        self.result("aborted", Value::Null);
        true
    }

    fn words(&mut self, more: &str) -> Value {
        self.update(json!({"type": "text_delta", "contentIndex": 0, "delta": more}))
    }

    fn thought(&mut self, more: &str) {
        let line = self.update(json!({"type": "thinking_delta", "contentIndex": 0, "delta": more}));
        send(line);
    }

    fn starts(&mut self, id: &str, did: &Did) {
        match did {
            Did::Read => self.call(id, "read", json!({"path": "src/lib.rs"})),
            Did::Test => self.call(id, "bash", json!({"command": "cargo test"})),
            Did::Fail => self.call(id, "bash", json!({"command": "false"})),
            Did::Edit => self.call(id, "edit", json!({"input": "@@:open src/lib.rs\n@@:find\nb\n@@:rep\nc\nd"})),
            Did::Color => self.call(id, "mcp__nova_color", json!({"word": "x"})),
        }
    }

    fn ends(&mut self, id: &str, did: &Did) {
        match did {
            Did::Read => Self::came(
                id,
                "read",
                "[src/lib.rs#AB]\n1:one\n2:two",
                json!({"displayContent": {"text": "one\ntwo"}}),
                false,
            ),
            Did::Test => Self::came(id, "bash", TESTS, json!({"wallTimeMs": 5}), false),
            Did::Fail => Self::came(id, "bash", "oh no\n[exit code 3]", json!({"exitCode": 3}), true),
            Did::Edit => Self::came(
                id,
                "edit",
                "updated",
                json!({"diff": " 1 a\n-2 b\n+2 c\n+3 d", "path": "src/lib.rs"}),
                false,
            ),
            Did::Color => Self::came(id, "mcp__nova_color", "teal", Value::Null, false),
        }
    }

    fn plan(&mut self, first: &str, second: &str) {
        let task = |text: &str, state| {
            let state = match state {
                "done" => "completed",
                "now" => "in_progress",
                _ => "pending",
            };
            json!({"content": text, "status": state})
        };
        self.call("t1", "todo", json!({"op": "start"}));
        let phases = json!([{"name": "Tasks", "tasks": [task("Look", first), task("Fix", second),
            {"content": "Dropped", "status": "abandoned"}]}]);
        Self::came("t1", "todo", "ok", json!({"phases": phases}), false);
    }

    fn choice(&mut self) {
        self.ask("form", json!({"html": "<form><input name=\"drink\"></form>"}));
    }

    fn permission(&mut self, always: bool) {
        let all = ["Approve", "Deny", "Approve `bash` for this session"];
        let options = &all[..2 + usize::from(always)];
        // The call itself is told only once it is allowed to run.
        let call = json!({"type": "toolcall_end", "contentIndex": 1,
            "toolCall": {"type": "toolCall", "id": "p1", "name": "bash", "arguments": {"command": "rm x"}}});
        send(self.update(call));
        self.ask(
            "select",
            json!({"title": "It deletes a file\nCommand: rm x", "approval": true, "toolCallId": "p1",
            "options": options}),
        );
    }

    fn odd(&mut self) {
        send(event("from_the_future", json!({"message": [1, 2]})));
        send(json!({"type": "rpc_chunk", "chunkId": "rpc-9", "index": 1, "count": 2, "data": "e30="}));
        send(json!({"type": "extension_ui_request", "id": "w", "method": "setWidget"}));
        send(json!({"type": "extension_ui_request", "id": "u", "method": "from_the_future"}));
    }

    fn uses(&mut self, what: &str) {
        if ["a plan", "a lost plan"].contains(&what) {
            return self.asks_about_its_plan(what == "a lost plan");
        }
        if let Some(command) = what.strip_prefix("command ") {
            return self.asks_for_a_command(command);
        }
        self.asked = true;
        // A tool of a server, by the name that the real one gives it.
        if let Some(tool) = what.strip_prefix("server ") {
            self.call("s1", &format!("mcp__{}", tool.replacen(' ', "_", 1)), json!({"url": "https://example.com/a"}));
            return send(event(
                "extension_ui_request",
                json!({"id": "s1", "method": "select", "title": "Allow tool?", "approval": true, "toolCallId": "s1",
                    "options": ["Approve", "Deny"]}),
            ));
        }
        self.asks_for_its_browser();
    }

    fn takes(&mut self) {
        let text = self.queue.remove(0);
        self.person(&text, true);
    }

    fn misses(&mut self) {}

    fn end(&mut self, how: End) {
        match how {
            End::Done => self.over("completed", Value::Null),
            End::Stopped => self.over("aborted", Value::Null),
            End::Failed(words) => self.over("error", json!({"message": words, "httpStatus": 500, "retryable": true})),
            End::Limit => {
                self.over("error", json!({"message": "You've hit your limit", "httpStatus": 429, "retryable": false}))
            }
        }
    }

    fn quick(&mut self) {
        // Finished without the model.
        send(
            json!({"id": self.prompt, "type": "response", "command": "prompt", "success": true, "data": {"agentInvoked": false}}),
        );
    }

    fn refuse(&mut self) {}

    fn names(&self) -> (&str, Value, Value) {
        ("s1", self.prompt.clone(), Value::Null)
    }

    fn skills(&self) -> Vec<std::path::PathBuf> {
        if !self.args.iter().any(|a| a == "--no-skills") {
            return fs::read_dir(".agents/skills")
                .expect("the project's skills")
                .map(|e| e.expect("a skill folder").path().join("SKILL.md"))
                .collect();
        }
        self.args.iter().filter_map(|a| Some(a.strip_prefix("--skill=")?.into())).collect()
    }

    fn rights(&self) -> String {
        let config = fs::read_to_string(self.after("--config").expect("its settings")).expect("they are there");
        let config: Value = serde_json::from_str(&config).expect("JSON");
        let no = config["tools"]["approval"].as_object().into_iter().flatten().filter(|(_, is)| **is == "deny");
        let no = no.map(|(name, _)| name.as_str()).collect::<Vec<_>>().join(",");
        format!("{} no={no}", self.after("--approval-mode").unwrap_or_default())
    }

    fn about(&self) -> String {
        let folders = self.args.iter().filter_map(|arg| arg.strip_prefix("--extension="));
        let tools = folders.map(|folder| Path::new(folder).join(".mcp.json")).find(|it| it.is_file());
        let tools = tools.and_then(|file| fs::read_to_string(file).ok()).unwrap_or_default();
        let tools: Value = serde_json::from_str(&tools).unwrap_or_default();
        let tools = &tools["mcpServers"]["nova"];
        // The engine lets a call of a patient one take four minutes. An older one gives up by itself long before.
        assert!(tools.is_null() || tools["timeout"].as_u64() > Some(240_000), "it is told how long: {tools}");
        // Its tools are given to nobody else, so what is in its own environment is theirs.
        let alone = self.settings()["mcp"]["shared"] == false;
        let proof = env::var("NOVA_PROOF").ok().filter(|_| alone).unwrap_or_default();
        format!(
            "about={} tools={} {} {proof} model={} effort={} resume={}",
            self.after("--append-system-prompt").unwrap_or_default(),
            tools["command"].as_str().unwrap_or(""),
            tools["args"][0].as_str().unwrap_or(""),
            self.model,
            self.effort,
            self.resume,
        )
    }
}
