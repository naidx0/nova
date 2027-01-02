//! Speaks like `codex app-server`.

#[path = "common.rs"]
mod common;
use common::*;
use serde_json::{Value, json};
use std::env;

#[derive(Default)]
struct Codex {
    open: Value,
    turn: Value,
    turns: u32,
    /// A command of its own runs on behind, and is not stopped so many times.
    serves: Option<u32>,
    /// So often it does not end a helper.
    no: u32,
    /// So often it does not end the command of a helper.
    holds: u32,
    /// The turn that runs, by name.
    now: String,
    /// The request in hand: a turn or a steer.
    id: Value,
    /// Our numbers for the steers that it has not read.
    steers: Vec<Value>,
    running: bool,
    asked: bool,
    lost: bool,
    total: u64,
    used: u64,
    /// How it thinks about names: like an older one, for ever, or as it should.
    names: String,
    /// Nobody is signed in where it was started.
    out: bool,
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    if args.first().is_some_and(|it| it == "exec") {
        let says = answer();
        if !args.iter().any(|it| it == "--json") {
            return println!("{says}");
        }
        return {
            send(json!({"type": "item.completed", "item": {"type": "agent_message", "text": says}}));
            send(
                json!({"type": "turn.completed", "usage": {"input_tokens": 9, "cached_input_tokens": 0, "output_tokens": 1}}),
            );
        };
    }
    let out = home("CODEX_HOME") == Some(false);
    if env::args().nth(1).is_some_and(|it| it.starts_with("log")) {
        return;
    }
    let names = start();
    run(Codex { out, lost: names == "lost", names, ..Codex::default() });
}

fn reply(id: &Value, result: Value) {
    send(json!({"jsonrpc": "2.0", "id": id, "result": result}));
}

fn fail(id: &Value, message: &str) {
    send(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32600, "message": message}}));
}

impl Codex {
    /// In the thread that is only there for a name.
    fn thinks(&self, params: &Value) {
        let turn = |status: &str| json!({"id": "nt1", "items": [], "status": status, "error": null});
        reply(&self.id, json!({"turn": turn("inProgress")}));
        send(json!({"method": "turn/started", "params": {"threadId": "n1", "turn": turn("inProgress")}}));
        let asked = params["effort"] == "minimal" && params["outputSchema"]["required"] == json!(["name"]);
        let text = params["input"][0]["text"].as_str().unwrap_or_default();
        match self.names.as_str() {
            "slow" => {}
            _ if self.names == "old" || !asked => self.names("nt1", "Asked wrongly"),
            _ => self.names("nt1", &format!("About: {text}")),
        }
    }

    fn names(&self, turn: &str, name: &str) {
        let tell = |method: &str, more: Value| {
            let mut params = json!({"threadId": "n1", "turnId": turn});
            more.as_object().into_iter().flatten().for_each(|(name, value)| params[name] = value.clone());
            send(json!({"jsonrpc": "2.0", "method": method, "params": params}));
        };
        let said = json!({"name": name}).to_string();
        tell("item/agentMessage/delta", json!({"itemId": "nm", "delta": said}));
        tell("item/completed", json!({"item": {"type": "agentMessage", "id": "nm", "text": said}}));
        let count = json!({"totalTokens": 7777, "inputTokens": 7000, "cachedInputTokens": 0, "outputTokens": 777});
        let usage = json!({"total": count, "last": count, "modelContextWindow": 9});
        tell("thread/tokenUsage/updated", json!({"tokenUsage": usage}));
        tell("turn/completed", json!({"turn": {"id": turn, "items": [], "status": "completed", "error": null}}));
    }

    fn tell(&self, method: &str, more: Value) -> Value {
        let mut params = json!({"threadId": "t1", "turnId": self.now});
        more.as_object().into_iter().flatten().for_each(|(name, value)| params[name] = value.clone());
        json!({"jsonrpc": "2.0", "method": method, "params": params})
    }

    fn ask(&mut self, method: &str, params: Value) {
        self.asked = true;
        let mut line = self.tell(method, params);
        line["id"] = 0.into();
        send(line);
    }

    fn about_turn(&self, status: &str, error: Value) -> Value {
        json!({"turn": {"id": self.now, "items": [], "status": status, "error": error}})
    }

    fn over(&mut self, status: &str, error: Value) {
        self.running = false;
        self.used = USED;
        self.counts();
        send(self.tell("turn/completed", self.about_turn(status, error)));
    }

    fn compacts(&mut self) {
        let item = json!({"item": {"type": "contextCompaction", "id": "k1"}});
        send(self.tell("item/started", item.clone()));
        self.used = SHORT;
        self.counts();
        send(self.tell("item/completed", item));
        // Said in the old way as well.
        send(self.tell("thread/compacted", json!({})));
    }

    fn counts(&mut self) {
        let count = |total| {
            json!({"totalTokens": total, "inputTokens": total - 5, "cachedInputTokens": 90, "cacheWriteInputTokens": 4,
                "outputTokens": 5, "reasoningOutputTokens": 2})
        };
        // The count of the whole talk goes on, and is told twice.
        self.total += 105;
        let mut total = count(self.total);
        total["outputTokens"] = (5 * self.turns).into();
        total["inputTokens"] = (100 * self.turns).into();
        total["cachedInputTokens"] = (90 * self.turns).into();
        total["cacheWriteInputTokens"] = (4 * self.turns).into();
        total["reasoningOutputTokens"] = (2 * self.turns).into();
        for _ in 0..2 {
            let usage = json!({"total": total, "last": count(self.used), "modelContextWindow": 1000});
            send(self.tell("thread/tokenUsage/updated", json!({"tokenUsage": usage})));
        }
    }

    fn heard(&self) {
        let item =
            json!({"type": "userMessage", "id": "m1", "clientId": self.turn["clientUserMessageId"], "content": []});
        send(self.tell("item/started", json!({"item": item})));
    }

    fn item(did: &Did, id: &str) -> Value {
        let file = env::current_dir().unwrap_or_default().join("src/lib.rs");
        let command = |command: &str, action: Value| {
            json!({"type": "commandExecution", "id": id, "command": format!("\"pwsh.exe\" -Command '{command}'"),
                "commandActions": [action], "status": "inProgress", "aggregatedOutput": null, "exitCode": null, "durationMs": null})
        };
        match did {
            Did::Read => command("cat src/lib.rs", json!({"type": "read", "command": "cat src/lib.rs", "path": file})),
            Did::Test => command("cargo test", json!({"type": "unknown", "command": "cargo test"})),
            Did::Fail => command("false", json!({"type": "unknown", "command": "false"})),
            Did::Edit => json!({"type": "fileChange", "id": id, "status": "inProgress", "changes": [
                {"path": file, "kind": {"type": "update", "move_path": null}, "diff": "@@ -1,2 +1,3 @@\n a\n-b\n+c\n+d\n"}]}),
            Did::Color => {
                json!({"type": "mcpToolCall", "id": id, "server": "nova", "tool": "color", "status": "inProgress",
                "arguments": {"word": "x"}, "result": null, "error": null, "durationMs": null})
            }
        }
    }
}

/// What its tool for the computer and for browsers asks, as the version of 26.1218 has it: read there, not recorded.
fn outside(what: &str) -> Option<(Value, &'static str, Value)> {
    let site = |origin: &str| {
        json!({"codex_approval_kind": "mcp_tool_call", "connector_id": "browser-use", "connector_name": "Chrome",
            "persist": "always", "tool_name": "access_browser_origin", "tool_params": {"origin": origin}, "origin": origin})
    };
    let app = |id: &str, name: &str, persist: Value| {
        json!({"codex_approval_kind": "mcp_tool_call", "connector_id": "computer-use", "connector_name": "Computer Use",
            "persist": persist, "riskLevel": "low", "tool_name": "get_app", "tool_params": {"app": id},
            "tool_params_display": [{"name": "app", "display_name": "App", "value": name}]})
    };
    let field = |name: &str, about: Value| json!({"requestedSchema": {"type": "object", "properties": {name: about}, "required": [name]}});
    let bare = json!({});
    Some(match what {
        "notes" => {
            let meta = app("com.apple.Notes", "Notes", json!(["session", "always"]));
            (meta, "Allow Computer Use to use \"Notes\"?", bare)
        }
        "notes always" => {
            (app("com.apple.Notes", "Notes", json!("always")), "Allow Computer Use to use \"Notes\"?", bare)
        }
        "site" => (site("https://example.com"), "Allow Chrome to access https://example.com?", bare),
        "upload" => {
            let mut meta = site("https://example.com");
            meta["tool_name"] = "upload_browser_files".into();
            (meta, "Allow Chrome to upload a file?", bare)
        }
        "robot" => {
            let meta =
                json!({"codex_approval_kind": "mcp_tool_call", "connector_id": "robot-arm", "connector_name": "Robot"});
            (meta, "Allow Robot to move?", bare)
        }
        "form" => (json!({}), "Before it goes on", field("size", json!({"type": "integer", "title": "How many?"}))),
        "tick" => (json!({}), "Before it goes on", field("allow", json!({"type": "boolean", "title": "Solve it?"}))),
        "password" => (json!({}), "Sign in", field("word", json!({"type": "string", "format": "password"}))),
        "url" => {
            let more = json!({"mode": "url", "url": "https://example.com/in", "elicitationId": "e1"});
            (json!({}), "Sign in there", more)
        }
        "file" => {
            (json!({}), "Sign in there", json!({"mode": "url", "url": "file:///etc/hosts", "elicitationId": "e1"}))
        }
        "touch" => (json!({}), "Is it you?", json!({"mode": "openai/userVerification"})),
        _ => return None,
    })
}

/// What it asks by itself before it does something.
fn itself(what: &str) -> (&'static str, Value) {
    match what {
        "files" => ("item/fileChange/requestApproval", json!({"itemId": "i3", "grantRoot": null, "reason": null})),
        _ => (
            "item/permissions/requestApproval",
            json!({"itemId": "i4", "cwd": env::current_dir().unwrap_or_default(), "reason": null,
                "permissions": {"network": {"enabled": true}, "fileSystem": null}}),
        ),
    }
}

impl Fake for Codex {
    fn hear(&mut self, line: Value) -> Option<In> {
        let params = &line["params"];
        let text = || Some(params["input"][0]["text"].as_str()?.to_owned());
        let Some(method) = line["method"].as_str() else {
            if line["error"].is_object() {
                return Some(In::Refused);
            }
            let result = &line["result"];
            if !std::mem::take(&mut self.asked) {
                return None;
            }
            if let Some(action) = result["action"].as_str() {
                let kept = result["_meta"]["persist"].as_str().map_or(String::new(), |it| format!(" {it}"));
                let said = result["content"].as_object().filter(|it| !it.is_empty());
                let said = said.map_or(String::new(), |it| format!(" {}", json!(it)));
                return Some(In::Answer(format!("{action}{kept}{said}")));
            }
            return Some(In::Answer(match result["decision"].as_str() {
                Some("accept") => "allowed".into(),
                Some("acceptForSession") => "always".into(),
                Some(_) => "denied".into(),
                None if result["permissions"].is_object() => format!("given {}", result["permissions"]),
                None => picked(&result["answers"]["drink"]["answers"]),
            }));
        };
        if method == "turn/interrupt" && params["threadId"] == "t3" {
            if self.no > 0 || params["turnId"] != "h1" {
                self.no = self.no.saturating_sub(1);
                fail(&line["id"], "not now");
                return None;
            }
            reply(&line["id"], json!({}));
            let turn = json!({"id": "h1", "items": [], "status": "interrupted", "error": null});
            send(json!({"method": "turn/completed", "params": {"threadId": "t3", "turn": turn}}));
            return Some(In::Answer(String::new()));
        }
        if method == "turn/interrupt" {
            reply(&line["id"], json!({}));
            if params["threadId"] == "n1" {
                self.names(params["turnId"].as_str().unwrap_or_default(), "Too late");
                return None;
            }
            return Some(In::Stop);
        }
        self.id = line["id"].clone();
        match method {
            "initialize" => {
                let version = if self.names == "older" { "0.114.0" } else { "1.2.3" };
                reply(&self.id, json!({"userAgent": format!("nova/{version} (Windows 1; x86_64) nova")}));
            }
            "config/read" if self.names == "unread" => fail(&self.id, "the config cannot be read"),
            "config/read" => {
                let servers = json!({"nova": {"command": "theirs"}, "person": {"command": "x"}, "a.b": {"url": "y"}});
                reply(&self.id, json!({"config": {"mcp_servers": servers}, "origins": {}}));
            }
            "account/read" if self.out => reply(&self.id, json!({"requiresOpenaiAuth": true, "account": null})),
            "account/read" => reply(
                &self.id,
                json!({"requiresOpenaiAuth": true, "account": {"type": "chatgpt", "email": "someone@example.com",
                    "planType": "plus", "workspaceName": null}}),
            ),
            "account/rateLimits/read" => reply(
                &self.id,
                json!({"rateLimits": {"limitId": "codex", "planType": "plus",
                    "primary": {"usedPercent": 34, "resetsAt": 1_800_000_000, "windowDurationMins": 300},
                    "secondary": {"usedPercent": 61, "resetsAt": null, "windowDurationMins": 10080},
                    "credits": {"hasCredits": true, "unlimited": false, "balance": "12.5"},
                    "individualLimit": {"used": "300", "limit": "1000", "remainingPercent": 70, "resetsAt": 1_800_000_000}}}),
            ),
            "model/list" => {
                let mut all = vec![
                    json!({"id": "gone", "displayName": "Gone", "hidden": true, "supportedReasoningEfforts": [],
                        "upgradeInfo": {"model": "big", "upgradeCopy": null, "retirementAt": 1_798_000_000}}),
                    json!({"id": "big", "displayName": "Big", "hidden": false, "defaultReasoningEffort": "low",
                        "supportedReasoningEfforts": [{"reasoningEffort": "low"}, {"reasoningEffort": "high"}]}),
                    json!({"id": "little", "displayName": "Little", "description": "Fast and affordable model for easier tasks.",
                        "hidden": false, "supportedReasoningEfforts": [{"reasoningEffort": "low"}, {"reasoningEffort": "minimal"}],
                        "upgradeInfo": {"model": "big", "retirementAt": null}}),
                    json!({"id": "secret", "displayName": "Secret", "hidden": true, "supportedReasoningEfforts": []}),
                ];
                all.retain(|it| it["hidden"] != true || params["includeHidden"] == true);
                reply(&self.id, json!({"data": all}));
            }
            "skills/list" => {
                let skill = |name: &str, on: bool| json!({"name": name, "description": "Look at a pull request\nand say what is wrong", "enabled": on});
                let folder = std::env::current_dir().unwrap_or_default();
                assert_eq!(params["cwds"].as_array().map(Vec::len), Some(1), "{} {params}", folder.display());
                reply(
                    &self.id,
                    json!({"data": [{"cwd": params["cwds"][0], "skills": [skill("review", true), skill("off", false)], "errors": []}]}),
                );
            }
            "thread/resume" if self.names == "another" => fail(
                &self.id,
                "This session was started with one account, and this run would send its history using another.",
            ),
            "thread/resume" if self.lost => fail(&self.id, "no rollout found for thread id t1"),
            "thread/start" if params["ephemeral"] == true => {
                let bare = params["isolatedDynamicTools"] == true && params["environments"] == json!([]);
                let told = params["baseInstructions"].is_string() && params["developerInstructions"].is_string();
                if !bare || !told || params["model"] != "little" || params["config"].is_object() {
                    fail(&self.id, "explicit isolation requires a fresh ephemeral thread");
                } else if self.names == "old" {
                    reply(&self.id, json!({"thread": {"id": "n1", "ephemeral": true}}));
                } else {
                    reply(&self.id, json!({"thread": {"id": "n1", "ephemeral": true, "environments": []}}));
                }
            }
            "turn/start" if params["threadId"] == "n1" => self.thinks(params),
            "thread/unsubscribe" => {
                reply(&self.id, json!({"status": "unsubscribed"}));
                std::fs::write("left", params["threadId"].as_str().unwrap_or_default()).expect("the folder");
            }
            "thread/start" | "thread/resume"
                if ["newer", "loose", "granular", "unknown"].contains(&&*self.names)
                    && params["approvalPolicy"] == "untrusted" =>
            {
                fail(
                    &self.id,
                    "Invalid request: unknown variant `untrusted`, expected one of `on-request`, `granular`, `never`",
                )
            }
            "thread/start" | "thread/resume" if ["newer", "loose", "granular", "unknown"].contains(&&*self.names) => {
                self.open = params.clone();
                let cwd = params["cwd"].as_str().unwrap_or_default();
                // Seen of 0.180.0: without a word it asks first in a folder that nobody trusts, and else only on request.
                let nobody = params["config"]["projects"][cwd]["trust_level"] == "untrusted" && self.names == "newer";
                let asks = match &*self.names {
                    _ if nobody => json!("untrusted"),
                    "granular" => {
                        json!({"granular": {"sandbox_approval": true, "rules": true, "mcp_elicitations": true}})
                    }
                    "unknown" => json!("sometimes"),
                    _ => json!("on-request"),
                };
                self.open["approvalPolicy"] = asks.clone();
                reply(&self.id, json!({"thread": {"id": "t1"}, "model": "big", "approvalPolicy": asks}));
            }
            "thread/start" | "thread/resume" if params["permissions"].is_string() && self.names != "looser" => {
                self.open = params.clone();
                let from = env::var("CODEX_HOME").ok().filter(|_| self.names == "tells");
                let mut from: Vec<_> = from.into_iter().map(|it| format!("{it}/AGENTS.md")).collect();
                from.push(format!("{}/AGENTS.md", params["cwd"].as_str().unwrap_or_default()));
                reply(
                    &self.id,
                    json!({"thread": {"id": "t1"}, "model": "big", "approvalPolicy": params["approvalPolicy"],
                        "activePermissionProfile": {"id": params["permissions"], "extends": null},
                        "instructionSources": from}),
                );
            }
            "thread/start" | "thread/resume"
                if self.names == "knows no later" && params.to_string().contains("omit_tools_from") =>
            {
                fail(&self.id, "failed to load configuration: unknown field `omit_tools_from`, expected `command`")
            }
            "thread/start" | "thread/resume"
                if self.names == "knows no check" && params["approvalsReviewer"] == "auto_review" =>
            {
                fail(&self.id, "Invalid request: unknown variant `auto_review`, expected `user`")
            }
            // So says one that is from before it, and one that does not find the place.
            "thread/fork" if self.lost => fail(&self.id, "Invalid request: unknown variant `thread/fork`"),
            "thread/fork" => {
                self.open = params.clone();
                let from = params["threadId"].as_str().unwrap_or_default();
                let place = params["lastTurnId"].as_str().map_or_else(String::new, |it| format!(" at {it}"));
                self.open["threadId"] = format!("copy of {from}{place}").into();
                assert_eq!(params["excludeTurns"], true, "it would send back all that was ever said");
                let id = match &*self.names {
                    "the same" => from.into(),
                    "without a name" => Value::Null,
                    _ => json!("t1"),
                };
                reply(
                    &self.id,
                    json!({"thread": {"id": id, "forkedFromId": from}, "model": "big",
                    "approvalsReviewer": params["approvalsReviewer"], "sandbox": {"type": "dangerFullAccess"}}),
                );
            }
            "thread/start" | "thread/resume" => {
                self.open = params.clone();
                let holds = match params["sandbox"].as_str() {
                    Some("danger-full-access") if self.names != "managed" => "dangerFullAccess",
                    Some("read-only") => "readOnly",
                    _ => "workspaceWrite",
                };
                if self.names == "no auto" && params["approvalsReviewer"] == "auto_review" {
                    self.open["approvalsReviewer"] = "user".into();
                }
                let who = &self.open["approvalsReviewer"];
                reply(
                    &self.id,
                    json!({"thread": {"id": "t1"}, "model": "big", "approvalsReviewer": who, "sandbox": {"type": holds}}),
                );
            }
            "turn/start" => {
                self.turns += 1;
                self.turn = params.clone();
                if self.open["threadId"].as_str().is_some_and(|it| it.starts_with("copy of ")) {
                    std::fs::write("heard", "").expect("the folder");
                }
                for word in ["approvalPolicy", "approvalsReviewer"].into_iter().filter(|it| !params[it].is_null()) {
                    self.open[word] = params[word].clone();
                }
                return text().map(In::Say);
            }
            "thread/backgroundTerminals/list" if matches!(self.serves, Some(79 | 80 | 81)) => {
                if self.holds == 0 {
                    self.holds += 1;
                    reply(&self.id, json!({"data": [], "nextCursor": null}));
                    return None;
                }
                if self.serves != Some(79) && self.holds == 1 {
                    if params["cursor"] != "next" {
                        reply(&self.id, json!({"data": [{"processId":"other"}], "nextCursor":"next"}));
                        return None;
                    }
                    self.holds += 1;
                    if self.serves == Some(81) {
                        fail(&self.id, "second page unavailable");
                    } else {
                        reply(&self.id, json!({"data":[{"processId":"term"}], "nextCursor":null}));
                    }
                    return None;
                }
                reply(&self.id, json!({"data": [], "nextCursor": null}));
                let mut item = Self::item(&Did::Test, "job");
                item["status"] = "failed".into();
                item["processId"] = "term".into();
                item["exitCode"] = 3.into();
                for _ in 0..2 {
                    send(self.tell("item/completed", json!({"item":item})));
                }
            }
            "thread/backgroundTerminals/list" if matches!(self.serves, Some(73 | 74 | 75)) => {
                if self.serves == Some(75) && self.holds == 0 {
                    self.holds += 1;
                    fail(&self.id, "list unavailable");
                    return None;
                }
                if self.serves == Some(73) && self.holds < 1 {
                    self.holds += 1;
                    reply(&self.id, json!({"data": [], "nextCursor": null}));
                    return None;
                }
                if self.serves.take() == Some(73) {
                    reply(&self.id, json!({"data": [], "nextCursor": null}));
                } else {
                    fail(&self.id, "list unavailable");
                }
                let mut item = Self::item(&Did::Test, "job");
                item["status"] = "failed".into();
                item["processId"] = "term".into();
                item["exitCode"] = 3.into();
                send(self.tell("item/completed", json!({"item": item})));
            }
            "thread/backgroundTerminals/list" => {
                let data = if self.serves.is_some() { json!([{"processId": "term"}]) } else { json!([]) };
                reply(&self.id, json!({"data": data, "nextCursor":null}));
                if self.serves == Some(78) {
                    let mut item = Self::item(&Did::Test, "job");
                    item["status"] = "completed".into();
                    item["processId"] = "term".into();
                    item["exitCode"] = 0.into();
                    send(self.tell("item/completed", json!({"item":item})));
                }
            }
            "thread/backgroundTerminals/terminate" if params["threadId"] == "t3" => {
                let ends = params["processId"] == "h7" && self.holds == 0;
                self.holds = self.holds.saturating_sub(1);
                reply(&self.id, json!({"terminated": ends}));
                if ends {
                    let item = json!({"type": "commandExecution", "id": "hc", "command": "sleep 80", "processId": "h7",
                        "status": "failed", "exitCode": 137, "aggregatedOutput": ""});
                    send(
                        json!({"method": "item/completed", "params": {"threadId": "t3", "turnId": "h1", "item": item}}),
                    );
                }
            }
            "thread/backgroundTerminals/terminate" => {
                match self.serves.filter(|_| params["processId"] == "term") {
                    Some(no) if no > 1 => fail(&self.id, "it cannot be stopped"),
                    no => reply(&self.id, json!({"terminated": no == Some(0)})),
                }
                self.serves = self.serves.and_then(|no| no.checked_sub(1));
            }
            "thread/compact/start" => return Some(In::Shorten),
            "turn/steer" if no_back(&params.to_string()) => fail(&self.id, "not now"),
            "turn/steer" if self.running => {
                self.steers.push(params["clientUserMessageId"].clone());
                return text().map(In::Steer);
            }
            "turn/steer" => fail(&self.id, "no active turn to steer"),
            _ => {}
        }
        None
    }

    fn began(&mut self) {
        (self.running, self.now) = (true, format!("u{}", self.turns));
        reply(&self.id, self.about_turn("inProgress", Value::Null));
        send(self.tell("turn/started", self.about_turn("inProgress", Value::Null)));
        self.heard();
    }

    fn wakes(&mut self) {
        (self.running, self.now) = (true, "w1".into());
        send(self.tell("turn/started", self.about_turn("inProgress", Value::Null)));
    }

    fn joins(&mut self) {
        reply(&self.id, self.about_turn("inProgress", Value::Null));
        self.heard();
    }

    fn words(&mut self, more: &str) -> Value {
        self.tell("item/agentMessage/delta", json!({"itemId": "w1", "delta": more}))
    }

    fn thought(&mut self, more: &str) {
        send(self.tell("item/reasoning/summaryTextDelta", json!({"itemId": "r1", "delta": more})));
    }

    fn starts(&mut self, id: &str, did: &Did) {
        send(self.tell("item/started", json!({"item": Self::item(did, id)})));
    }

    fn sends(&mut self, no: u32) {
        self.no = no;
        let item = json!({"type": "subAgentActivity", "id": "job", "kind": "started", "agentPath": "/root/Pear", "agentThreadId": "t3"});
        send(self.tell("item/completed", json!({"item": item})));
        let of = |method: &str, more: Value| {
            let mut params = json!({"threadId": "t3", "turnId": "h1"});
            params.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
            send(json!({"method": method, "params": params}));
        };
        of("turn/started", json!({"turn": {"id": "h1", "items": [], "status": "inProgress", "error": null}}));
        let asked =
            json!({"type": "userMessage", "id": "hm", "content": [{"type": "text", "text": "Look at the pear."}]});
        of("item/completed", json!({"item": asked}));
    }

    fn sends_work(&mut self) {
        self.sends(0);
        self.holds = 1;
        let item = json!({"type": "commandExecution", "id": "hc", "command": "sleep 80", "processId": "h7",
            "status": "inProgress", "exitCode": null});
        send(json!({"method": "item/started", "params": {"threadId": "t3", "turnId": "h1", "item": item}}));
    }

    fn serves(&mut self, no: u32) {
        self.serves = Some(no);
        self.background();
    }

    fn lives(&mut self) {
        self.serves = Some(0);
        let mut item = Self::item(&Did::Test, "job");
        item["processId"] = "term".into();
        send(self.tell("item/started", json!({"item": item})));
    }

    fn background(&mut self) {
        self.starts("job", &Did::Test);
        let mut item = Self::item(&Did::Test, "job");
        item["status"] = "completed".into();
        item["processId"] = "term".into();
        send(self.tell("item/completed", json!({"item":item})));
    }

    fn preview(&self) {
        for delta in ["compil", "ing"] {
            send(self.tell("item/commandExecution/outputDelta", json!({"itemId": "c1", "delta": delta})));
        }
    }

    fn prints(&mut self, id: &str, more: &str) {
        send(self.tell("item/commandExecution/outputDelta", json!({"itemId": id, "delta": more})));
    }

    fn ends(&mut self, id: &str, did: &Did) {
        let mut item = Self::item(did, id);
        let (output, exit) = match did {
            Did::Read => ("one\ntwo\n", 0),
            Did::Test => (TESTS, 0),
            Did::Fail => ("oh no", 3),
            _ => ("", 0),
        };
        item["status"] = if exit == 0 { "completed" } else { "failed" }.into();
        (item["aggregatedOutput"], item["exitCode"]) = (output.into(), exit.into());
        if let Did::Color = did {
            item["result"] = json!({"content": [{"type": "text", "text": "teal"}]});
        }
        send(self.tell("item/completed", json!({"item": item})));
    }

    fn plan(&mut self, first: &str, second: &str) {
        let name = |state| match state {
            "done" => "completed",
            "now" => "inProgress",
            _ => "pending",
        };
        let plan = json!([{"step": "Look", "status": name(first)}, {"step": "Fix", "status": name(second)}]);
        send(self.tell("turn/plan/updated", json!({"explanation": null, "plan": plan})));
    }

    fn choice(&mut self) {
        let question = json!({"id": "drink", "header": "Drink", "question": "Tea or coffee?", "isOther": true,
            "isSecret": false, "options": options()});
        self.ask("item/tool/requestUserInput", json!({"itemId": "i1", "questions": [question], "isBlocking": false}));
    }

    fn wonders(&mut self) {
        // As version 0.179.0 sent it: a message with the questions in it, whole, and nothing to answer to.
        let two =
            json!([{"title": "Tea or coffee?", "options": ["Tea", "Coffee"]}, {"title": "How much?", "options": null}]);
        let text = "I made both.\nTea or coffee?\n- Tea\n- Coffee\nHow much?";
        let item = json!({"type": "agentMessage", "id": "q1", "phase": "final_answer", "delivery": "async", "text": text,
            "questions": two, "moderation": null, "memoryCitation": null});
        send(self.tell("item/started", json!({"item": item})));
        send(self.tell("item/completed", json!({"item": item})));
    }

    fn permission(&mut self, always: bool) {
        let decisions =
            if always { json!(["accept", "acceptForSession", "cancel"]) } else { json!(["accept", "cancel"]) };
        self.ask(
            "item/commandExecution/requestApproval",
            json!({"itemId": "i2", "reason": "It deletes a file", "availableDecisions": decisions,
            "command": "pwsh -Command 'rm x'", "commandActions": [{"type": "unknown", "command": "rm x"}]}),
        );
    }

    fn helper_asks(&mut self) {
        let item = json!({"type": "subAgentActivity", "id": "call-a1", "kind": "started", "agentPath": "/root/pear",
            "agentThreadId": "a1"});
        send(self.tell("item/started", json!({"item": item})));
        send(self.tell("item/completed", json!({"item": item})));
        send(self.tell("turn/started", json!({"threadId": "a1", "turn": {"id": "h1", "items": []}})));
        self.ask(
            "item/commandExecution/requestApproval",
            json!({"threadId": "a1", "turnId": "h1", "itemId": "h2", "command": "rm x", "availableDecisions": ["accept", "cancel"],
                "commandActions": [{"type": "unknown", "command": "rm x"}]}),
        );
    }

    /// As 0.179 sent it to a program that had not said `approve`, without a model.
    fn uses(&mut self, server: &str) {
        if let Some(what) = server.strip_prefix("late ") {
            Fake::uses(self, what);
            self.asked = false;
            return send(self.tell("serverRequest/resolved", json!({"requestId": 0})));
        }
        if let Some(command) = server.strip_prefix("command ") {
            return self.ask(
                "item/commandExecution/requestApproval",
                json!({"itemId": "i3", "availableDecisions": ["accept", "cancel"], "command": command,
                    "commandActions": [{"type": "unknown", "command": command}]}),
            );
        }
        if server == "playwright" {
            return self.ask(
                "mcpServer/elicitation/request",
                json!({"serverName": server, "environmentId": null, "mode": "form",
                    "_meta": {"codex_approval_kind": "mcp_tool_call", "tool_name": "browser_navigate",
                        "tool_params": {"url": "https://example.com/a"}},
                    "message": "Allow it?", "requestedSchema": {"type": "object", "properties": {}}}),
            );
        }
        if let "files" | "rights" = server {
            let (method, params) = itself(server);
            return self.ask(method, params);
        }
        if let Some((meta, message, more)) = outside(server) {
            let mut params = json!({"serverName": "cua_repl", "environmentId": null, "mode": "form", "_meta": meta,
                "message": message, "requestedSchema": {"type": "object", "properties": {}}});
            more.as_object().into_iter().flatten().for_each(|(name, value)| params[name] = value.clone());
            return self.ask("mcpServer/elicitation/request", params);
        }
        self.ask(
            "mcpServer/elicitation/request",
            json!({"serverName": server, "environmentId": null, "mode": "form",
                "_meta": {"codex_approval_kind": "mcp_tool_call", "persist": ["session", "always"], "tool_name": "say",
                    "tool_description": "Tell another session", "tool_params": {"to": "x"}},
                "message": format!("Allow the {server} MCP server to run tool \"say\"?"),
                "requestedSchema": {"type": "object", "properties": {}}}),
        );
    }

    fn odd(&mut self) {
        send(self.tell("from/the/future", json!({"item": [1, 2]})));
        // A helper agent has a thread of its own.
        send(
            json!({"method": "item/agentMessage/delta", "params": {"threadId": "t2", "turnId": "x", "itemId": "y", "delta": "no"}}),
        );
        send(json!({"jsonrpc": "2.0", "id": 77, "method": "item/from/the/future", "params": {}}));
    }

    fn queues(&mut self) {
        reply(&self.id, json!({"turnId": "u1"}));
    }

    fn takes(&mut self) {
        self.queues();
        for steer in std::mem::take(&mut self.steers) {
            let item = json!({"type": "userMessage", "id": "m2", "clientId": steer, "content": []});
            send(self.tell("item/started", json!({"item": item})));
        }
    }

    fn misses(&mut self) {
        fail(&self.id, "no active turn to steer");
    }

    fn end(&mut self, how: End) {
        match how {
            End::Done => {
                let says = |limits: Value| {
                    send(json!({"method": "account/rateLimits/updated", "params": {"rateLimits": limits}}));
                };
                says(json!({"limitId": "codex", "planType": "plus",
                    "primary": {"usedPercent": 30, "resetsAt": 1_800_000_000, "windowDurationMins": 300},
                    "secondary": {"usedPercent": 61, "resetsAt": null, "windowDurationMins": 10080}}));
                says(
                    json!({"limitId": "codex_other", "primary": {"usedPercent": 99, "resetsAt": null}, "secondary": null}),
                );
                says(
                    json!({"primary": {"usedPercent": 34, "resetsAt": 1_800_000_000, "windowDurationMins": 300}, "secondary": null}),
                );
                self.over("completed", Value::Null);
            }
            End::Stopped => self.over("interrupted", Value::Null),
            End::Failed(words) => self.over("failed", json!({"message": words, "codexErrorInfo": "serverOverloaded"})),
            End::NoAnswer(says) => self.over("failed", says),
            End::Limit => {
                let (kind, says) = reached();
                let mut limits = json!({"primary": {"usedPercent": 100, "resetsAt": 1_800_000_000}, "secondary": null});
                if !kind.is_empty() {
                    limits["rateLimitReachedType"] = kind.into();
                }
                send(json!({"method": "account/rateLimits/updated", "params": {"rateLimits": limits}}));
                self.over("failed", json!({"message": says, "codexErrorInfo": "usageLimitExceeded"}));
            }
        }
    }

    fn shortens(&mut self) {
        if self.used == 0 {
            return fail(&self.id, TOO_LITTLE);
        }
        reply(&self.id, json!({}));
        self.now = "k".into();
        send(self.tell("turn/started", self.about_turn("inProgress", Value::Null)));
        self.compacts();
        send(self.tell("turn/completed", self.about_turn("completed", Value::Null)));
    }

    fn was_full(&mut self) {
        self.compacts();
    }

    fn quick(&mut self) {
        let id = self.id.clone();
        self.now = "q1".into();
        self.over("completed", Value::Null);
        reply(&id, self.about_turn("inProgress", Value::Null));
    }

    fn refuse(&mut self) {
        fail(&self.id, "not now");
    }

    fn names(&self) -> (&str, Value, Value) {
        ("t1", self.id.clone(), self.turn["clientUserMessageId"].clone())
    }

    fn skills(&self) -> Vec<std::path::PathBuf> {
        let entries = &self.open["config"]["skills"]["config"];
        let off = entries.as_array().into_iter().flatten().filter(|e| e["enabled"] == false);
        let cwd = std::path::Path::new(self.open["cwd"].as_str().expect("the project's folder"));
        std::fs::read_dir(cwd.join(".agents/skills"))
            .expect("the project's skills")
            .map(|e| e.expect("a skill folder").path().join("SKILL.md"))
            .filter(|file| !off.clone().any(|e| e["path"] == json!(file)))
            .collect()
    }

    fn rights(&self) -> String {
        if self.open["permissions"].is_string() {
            return self.open.to_string();
        }
        let reader = self.open["approvalsReviewer"].as_str().map(|it| format!(" {it}")).unwrap_or_default();
        format!("{} {}{reader}", self.open["approvalPolicy"], self.open["sandbox"]).replace('"', "")
    }

    fn at_hand(&self) -> String {
        let nova = &self.open["config"]["mcp_servers"]["nova"];
        if nova["omit_tools_from"] == json!(["deferred"]) { "nova".into() } else { String::new() }
    }

    fn about(&self) -> String {
        let text = |value: &Value| value.as_str().unwrap_or("").to_owned();
        let tools = &self.open["config"]["mcp_servers"]["nova"];
        // It hands on only what is named.
        let proof = tools["env_vars"][0].as_str().and_then(|name| std::env::var(name).ok()).unwrap_or_default();
        format!(
            "about={} tools={} {} {proof} model={} effort={} resume={}",
            text(&self.open["developerInstructions"]),
            text(&tools["command"]),
            text(&tools["args"][0]),
            text(&self.turn["model"]),
            text(&self.turn["effort"]),
            text(&self.open["threadId"]),
        )
    }
}
