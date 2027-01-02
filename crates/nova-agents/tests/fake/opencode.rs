//! The OpenCode 2.7 wire, from packages/cli/src/acp at anomalyco/opencode v2.7.0.
#![allow(clippy::unwrap_used)]
mod rules;

use rules::Rules;
use serde_json::{Value, json};
use std::{
    env,
    io::{self, BufRead, Write},
};

fn send(value: Value) {
    println!("{value}");
    io::stdout().flush().unwrap();
}
fn permission(id: Value, session: &str, call: &Value) {
    send(json!({"jsonrpc":"2.0","id":id,"method":"session/request_permission","params":{"sessionId":session,
        "toolCall":call,
        "options":[{"optionId":"once","kind":"allow_once","name":"Allow once"},{"optionId":"always","kind":"allow_always","name":"Always allow"},{"optionId":"reject","kind":"reject_once","name":"Reject"}]}}));
}
fn question(id: &str, session: &str) {
    send(
        json!({"jsonrpc":"2.0","id":id,"method":"elicitation/create","params":{"sessionId":session,"mode":"form","message":"Set up",
            "requestedSchema":{"type":"object","required":["q0","q1"],"properties":{
            "q0":{"type":"string","title":"Package manager","oneOf":[{"const":"npm","title":"Npm"},{"const":"bun","title":"Bun"}]},
            "q1":{"type":"array","title":"Languages","items":{"anyOf":[{"const":"js","title":"JavaScript"},{"const":"ts","title":"TypeScript"}]}}
        }}}}),
    );
}
fn reply(id: &Value, result: Value) {
    send(json!({"jsonrpc":"2.0","id":id,"result":result}))
}
fn message(method: &str, params: Value) {
    send(json!({"jsonrpc":"2.0","method":method,"params":params}))
}
fn update(change: Value) {
    message("session/update", json!({"sessionId":"ses_here","update":change}))
}
fn say(text: &str) {
    update(json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":text}}))
}
fn end(id: &Value) {
    update(json!({"sessionUpdate":"usage_update","used":1250,"size":100000,"cost":{"amount":0.012,"currency":"USD"}}));
    reply(id, json!({"stopReason":"end_turn","usage":{"inputTokens":100,"outputTokens":25,"totalTokens":125}}));
}

fn options(linked: bool, model: &str, effort: &str) -> Value {
    let mut models = vec![json!({"name":"OpenCode / Free","value":"opencode/free"})];
    if linked {
        models.extend(
            (0..400).map(|i| json!({"name":format!("Partner / Model {i}"),"value":format!("partner/models/{i}")})),
        );
    }
    let mut options = vec![
        json!({"id":"model","name":"Model","category":"model","type":"select","currentValue":model,"options":models}),
    ];
    if model != "opencode/free" {
        let high = if model == "partner/models/399" { "high" } else { "max" };
        let levels = [high, "default"].map(|e| json!({"name":e,"value":e}));
        options.push(json!({"id":"effort","name":"Effort","category":"thought_level","type":"select","currentValue":effort,"options":levels}));
    }
    let agents = ["build".into(), "plan".into()].into_iter().chain(Rules::read().agents());
    let agents: Vec<_> = agents.map(|it: String| json!({"name":it,"value":it})).collect();
    options.push(json!({"id":"mode","name":"Session Mode","category":"mode","type":"select","currentValue":"build","options":agents}));
    options.into()
}

fn helper() -> Value {
    json!({"id":"ses_child","parentID":"ses_here","depth":1,"title":"Review"})
}

fn event(data: Value) {
    let mut params = json!({"rootSessionId":"ses_here","childSessionId":"ses_child","parentSessionId":"ses_here","depth":1,"title":"Review"});
    params.as_object_mut().unwrap().extend(data.as_object().unwrap().clone());
    message("opencode/session/child_update", params);
}

fn child(on: bool) {
    let info = helper();
    update(
        json!({"sessionUpdate":"tool_call","toolCallId":"sub","kind":"think","name":"subagent","status":"pending","title":"subagent","rawInput":{}}),
    );
    update(
        json!({"sessionUpdate":"tool_call_update","toolCallId":"sub","kind":"think","status":"in_progress","title":"subagent",
        "rawInput":{"description":"Review","prompt":"Review details","agent":"explore"}}),
    );
    if on {
        event(
            json!({"rootSessionId":"somewhere_else","type":"status","status":"created","title":"Foreign","childSessionId":"ses_other"}),
        );
        event(json!({"type":"status","status":"created"}));
        event(json!({"type":"status","status":"running"}))
    }
    update(json!({"sessionUpdate":"tool_call_update","toolCallId":"sub","status":"completed",
        "rawOutput":{"metadata":{"sessionID":"ses_child","status":"running"}}}));
    for mut item in [
        json!({"sessionUpdate":"tool_call","toolCallId":"ses_child:read","kind":"read","status":"in_progress","title":"Review: read","rawInput":{"path":"details.rs"}}),
        json!({"sessionUpdate":"tool_call_update","toolCallId":"ses_child:read","status":"completed"}),
        json!({"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Checked details"}}),
    ] {
        item["_meta"] = json!({"opencode/child-session":info});
        if on { event(json!({"type":"update","update":item})) } else { update(item) }
    }
    if on {
        event(json!({"type":"status","status":"completed"}))
    }
}
fn main() {
    let profile = |what: &str| env::current_exe().unwrap().with_file_name(what).is_file();
    let mut unchanged = profile("unchanged");
    let mut silent = profile("unconfirmed");
    let mut empty = profile("empty-options");
    let mut switched = profile("switched");
    let linked = profile("connected") || profile("failed") || unchanged || silent || empty || switched;
    let args: Vec<_> = env::args().skip(1).collect();
    let version = if profile("old") { "2.5.0" } else { "2.7.0" };
    if args == ["--version"] {
        return println!("{version}");
    }
    if args == ["--standalone", "auth", "list", "--format", "json"] {
        if profile("broken") {
            return println!("invalid response");
        }
        if linked {
            send(json!([{"id":"partner","name":"Partner","connections":[{"type":"credential","label":"Work"}]}]));
            std::process::exit(i32::from(profile("failed")));
        }
        return send(json!([]));
    }
    assert_eq!(args, ["acp"]);
    let mut model = if linked { "partner/models/399" } else { "opencode/free" }.to_owned();
    let mut effort = if linked { "high" } else { "default" }.to_owned();
    let mut pending = Value::Null;
    let mut opening = Value::Null;
    let mut children = false;
    let mut wake_on_change = false;
    for line in io::stdin().lock().lines() {
        let packet: Value = serde_json::from_str(&line.unwrap()).unwrap();
        let (id, p) = (&packet["id"], &packet["params"]);
        match packet["method"].as_str().unwrap_or("") {
            "initialize" => {
                children = p["clientCapabilities"]["_meta"]["opencode/child-session-updates"] == true;
                reply(
                    id,
                    json!({"protocolVersion":1,"agentInfo":{"name":"OpenCode","version":version},
                    "authMethods":[{"id":"opencode-login","name":"Login with opencode","description":"Run opencode auth login in the terminal"}],
                    "agentCapabilities":{"loadSession":true,"sessionCapabilities":{"resume":{},"close":{},"delete":{}},
                        "promptCapabilities":{"embeddedContext":true,"image":true},"mcpCapabilities":{"http":true,"sse":false},
                        "_meta":{"opencode/child-session-updates":true}},"_meta":{"steering":{"supported":true}}}),
                );
            }
            "session/new" | "session/resume" => {
                opening = p.clone();
                let mut response = json!({"configOptions":options(linked,&model,&effort)});
                if packet["method"] == "session/new" {
                    response["sessionId"] = "ses_here".into()
                } else {
                    assert_eq!(p["sessionId"], "ses_here")
                }
                if profile("offline") {
                    send(json!({"id":id,"jsonrpc":"2.0","error":{"code":-32603,"message":"Catalog not ready"}}))
                } else if profile("login") {
                    send(
                        json!({"id":id,"jsonrpc":"2.0","error":{"code":-32000,"message":"provider authentication required"}}),
                    )
                } else {
                    reply(id, response)
                }
            }
            "session/delete" => {
                assert_eq!(p["sessionId"], "ses_here");
                if profile("free") {
                    std::fs::write(env::current_exe().unwrap().with_file_name("removed"), "").unwrap();
                }
                reply(id, json!({}));
            }
            "session/close" => reply(id, json!({})),
            "session/set_config_option" => {
                if std::mem::take(&mut unchanged) {
                    reply(id, json!({"configOptions":options(linked,&model,&effort)}));
                    continue;
                }
                if std::mem::take(&mut empty) {
                    reply(id, json!({"configOptions":[]}));
                    continue;
                }
                if std::mem::take(&mut switched) {
                    model = "partner/models/398".into();
                    effort = "default".into();
                    reply(id, json!({"configOptions":options(linked,&model,&effort)}));
                    continue;
                }
                if std::mem::take(&mut silent) {
                    reply(id, json!({}));
                    continue;
                }
                let value = p["value"].as_str().unwrap().to_owned();
                match p["configId"].as_str().unwrap() {
                    "model" => {
                        if std::mem::take(&mut wake_on_change) {
                            update(json!({"sessionUpdate":"agent_message_chunk","messageId":"msg_job",
                                "content":{"type":"text","text":"Before "}}));
                            reply(id, json!({"configOptions":options(linked,&value,"default")}));
                            model = value;
                            effort = "default".into();
                            std::thread::sleep(std::time::Duration::from_millis(500));
                            update(json!({"sessionUpdate":"agent_message_chunk","messageId":"msg_job",
                                "content":{"type":"text","text":"the prompt"}}));
                            continue;
                        }
                        model = value;
                        effort = "default".into();
                    }
                    "effort" => effort = value,
                    _ => panic!("A mode here changes the agent"),
                }
                reply(id, json!({"configOptions":options(linked,&model,&effort)}));
            }
            "session/prompt" => {
                assert!(pending.is_null());
                let ask = p["prompt"][0]["text"].as_str().unwrap();
                // "explore does shell ls": what that agent of it would do, by all rules that it has.
                if let Some((who, what)) = ask.split_once(" does ") {
                    let (action, resource) = what.split_once(' ').unwrap();
                    match Rules::read().say(who, action, resource) {
                        "ask" => {
                            pending = id.clone();
                            let call = json!({"toolCallId":"cmd","name":action,"kind":"execute","title":resource,
                                "rawInput":{"command":resource}});
                            permission(json!("approval"), "ses_here", &call);
                        }
                        says => {
                            say(says);
                            end(id);
                        }
                    }
                    continue;
                }
                match ask {
                    "rights" => {
                        let rules = Rules::read();
                        let is = |action: &str, on: &str| rules.say("build", action, on);
                        let (shell, outside) = (is("shell", "ls"), is("external_directory", "/else/*"));
                        say(&format!("commands {shell} outside {outside} edits {}", is("edit", "src/main.rs")));
                    }
                    "hold" => {
                        pending = id.clone();
                        say("working");
                        continue;
                    }
                    "ask" | "helper asks" | "foreign asks" | "warning" | "withdraw" | "title only"
                    | "completed asks" | "wrong parent asks" => {
                        pending = id.clone();
                        let mut call = json!({"toolCallId":"cmd","name":"shell","kind":"execute","title":"cargo check","rawInput":{"command":"cargo check"}});
                        if matches!(ask, "helper asks" | "completed asks" | "wrong parent asks") {
                            event(json!({"type":"status","status":"running"}));
                            call["_meta"] = json!({"opencode/child-session":helper()});
                            call["toolCallId"] = "ses_child:cmd".into();
                            if ask != "helper asks" {
                                event(json!({"type":"status","status":"completed"}));
                                if ask == "wrong parent asks" {
                                    call["_meta"]["opencode/child-session"]["parentID"] = "ses_else".into();
                                }
                            }
                        }
                        if ask == "warning" {
                            call["content"] = json!([{"type":"content","content":{"type":"text","text":"Flagged by policy"}},
                                {"type":"diff","path":"file","newText":"Preview"}]);
                        }
                        if ask == "title only" {
                            call.as_object_mut().unwrap().remove("rawInput");
                        }
                        let session = if ask == "foreign asks" { "other" } else { "ses_here" };
                        if ask == "withdraw" {
                            permission(json!(7), session, &call);
                            message("$/cancel_request", json!({"requestId":7}));
                            question("former", session);
                            message("$/cancel_request", json!({"requestId":"former"}));
                        }
                        permission(json!("approval"), session, &call);
                        continue;
                    }
                    "question" | "foreign question" => {
                        pending = id.clone();
                        question("form", if ask == "question" { "ses_here" } else { "other" });
                        continue;
                    }
                    "no answer" => {
                        send(
                            json!({"jsonrpc":"2.0","id":id,"error":serde_json::from_str::<Value>(&std::fs::read_to_string("no-answer").unwrap()).unwrap()}),
                        );
                        continue;
                    }
                    "quota" | "reset" | "busy" | "limit" | "no time" | "bad wait" | "login" => {
                        let (code, data) = match ask {
                            "quota" => (-32003, json!({"service":"session","errorName":"provider.quota"})),
                            "reset" => (
                                -32003,
                                json!({"service":"session","errorName":"provider.quota","retryAfterMs":3600000}),
                            ),
                            // OpenCode's session error for an HTTP 503 is provider.internal.
                            "busy" => {
                                (-32603, json!({"service":"session","errorName":"provider.internal","status":503}))
                            }
                            "no time" => (-32603, json!({"service":"session","errorName":"provider.rate-limit"})),
                            "bad wait" => (-32603, json!({"service":"session","status":429,"retryAfterMs":-1})),
                            "limit" => (
                                -32603,
                                json!({"service":"session","errorName":"provider.rate-limit","status":429,"retryAfterMs":20000}),
                            ),
                            _ => (-32000, json!({})),
                        };
                        send(
                            json!({"jsonrpc":"2.0","id":id,"error":{"code":code,"message":"Request failed","data":data}}),
                        );
                        continue;
                    }
                    "retry" => {
                        update(json!({"sessionUpdate":"session_info_update","_meta":{"opencode/retry":{
                            "attempt":2, "nextRetryAt":"2027-01-01T00:00:00.000Z",
                            "error":{"type":"provider.rate-limit","status":429,"message":"Too many requests","retryAfterMs":20000}
                        }}}));
                        update(json!({"sessionUpdate":"session_info_update","_meta":{"opencode/retry":null}}));
                        say("back")
                    }
                    "count" | "no snapshot" | "later" | "latest" | "write only" => {
                        let paid = match ask {
                            "count" => Some(0.012),
                            "later" => Some(0.032),
                            "latest" => Some(0.04),
                            _ => None,
                        };
                        if let Some(amount) = paid {
                            update(json!({"sessionUpdate":"usage_update","used":178,"size":100000,
                                "cost":{"amount":amount,"currency":"USD"}}));
                        }
                        // OpenCode's two-step response at packages/cli/test/acp/translate.test.ts:255.
                        let usage = match ask {
                            "count" => json!({"inputTokens":120,"outputTokens":15,"thoughtTokens":3,
                                "cachedReadTokens":150,"cachedWriteTokens":50,"totalTokens":338}),
                            "write only" => {
                                json!({"inputTokens":5,"cachedWriteTokens":20,"outputTokens":4,"totalTokens":29})
                            }
                            _ => json!({"inputTokens":12,"outputTokens":3,"totalTokens":15}),
                        };
                        reply(id, json!({"stopReason":"end_turn","usage":usage}));
                        continue;
                    }
                    "parts" | "helper parts" => {
                        let child = ask == "helper parts";
                        if child {
                            event(json!({"type":"status","status":"running"}));
                        }
                        for (id, text) in [
                            ("msg_a", "Checking the file."),
                            ("msg_a", " Still checking."),
                            ("msg_a:text:1", "Found it."),
                            ("msg_a:text:1", " Done."),
                        ] {
                            let item = json!({"sessionUpdate":"agent_message_chunk","messageId":id,
                                "content":{"type":"text","text":text}});
                            if child {
                                event(json!({"type":"update","update":item}));
                            } else {
                                update(item);
                            }
                        }
                        if child {
                            event(json!({"type":"status","status":"completed"}));
                        }
                    }
                    "projected stopped" | "projected failed" => {
                        child(false);
                        if ask == "projected stopped" {
                            reply(id, json!({"stopReason":"cancelled"}));
                        } else {
                            send(json!({"id":id,"jsonrpc":"2.0","error":{"code":-32603,"message":"provider failed"}}));
                        }
                        continue;
                    }
                    "projected" => {
                        child(false);
                        say("finished");
                    }
                    "wake on change" => {
                        wake_on_change = true;
                        say("ready");
                    }
                    "wake" => {
                        end(id);
                        message(
                            "session/update",
                            json!({"sessionId":"foreign","update":{"sessionUpdate":"agent_message_chunk",
                            "messageId":"msg_other","content":{"type":"text","text":"Elsewhere"}}}),
                        );
                        update(json!({"sessionUpdate":"agent_message_chunk","messageId":"msg_job",
                            "content":{"type":"text","text":"Job "}}));
                        std::thread::sleep(std::time::Duration::from_millis(500));
                        update(json!({"sessionUpdate":"agent_message_chunk","messageId":"msg_job",
                            "content":{"type":"text","text":"finished"}}));
                        update(
                            json!({"sessionUpdate":"tool_call","toolCallId":"read","kind":"read","status":"in_progress",
                            "title":"read","rawInput":{"path":"summary.txt"}}),
                        );
                        update(json!({"sessionUpdate":"tool_call_update","toolCallId":"read","status":"completed"}));
                        update(json!({"sessionUpdate":"agent_message_chunk","messageId":"msg_event",
                            "content":{"type":"text","text":"Event delivered"}}));
                        continue;
                    }
                    "long wake" => {
                        end(id);
                        for at in 0..8 {
                            std::thread::sleep(std::time::Duration::from_millis(400));
                            update(json!({"sessionUpdate":"agent_message_chunk","messageId":"msg_long",
                                "content":{"type":"text","text":format!("{at} ")}}));
                        }
                        continue;
                    }
                    "restart child" => {
                        event(json!({"type":"status","status":"running"}));
                        event(json!({"type":"status","status":"completed"}));
                        end(id);
                        event(json!({"type":"status","status":"running"}));
                        event(json!({"type":"update","update":{"sessionUpdate":"agent_message_chunk",
                            "content":{"type":"text","text":"Rechecked"}}}));
                        event(json!({"type":"status","status":"completed"}));
                        continue;
                    }
                    "early parent" | "late descendant" | "recheck parent" => {
                        event(json!({"type":"status","status":"running"}));
                        if ask == "late descendant" {
                            end(id);
                        }
                        let nested = |detail: Value| {
                            let mut body = json!({"childSessionId":"ses_grandchild","parentSessionId":"ses_child","title":"Details","depth":2});
                            body.as_object_mut().unwrap().extend(detail.as_object().unwrap().clone());
                            event(body);
                        };
                        let launcher = |mut item: Value| {
                            item["toolCallId"] = "ses_child:sub".into();
                            item["_meta"] = json!({"opencode/child-session":helper()});
                            event(json!({"type":"update","update":item}));
                        };
                        launcher(
                            json!({"sessionUpdate":"tool_call","name":"subagent","kind":"think","title":"Review: subagent","status":"pending"}),
                        );
                        launcher(
                            json!({"sessionUpdate":"tool_call_update","status":"in_progress","rawInput":{"description":"Details","prompt":"Check the details"}}),
                        );
                        nested(json!({"type":"status","status":"created"}));
                        launcher(json!({"sessionUpdate":"tool_call_update","status":"completed",
                            "rawOutput":{"metadata":{"sessionID":"ses_grandchild","status":"running"}}}));
                        event(json!({"type":"status","status":"completed"}));
                        if ask == "recheck parent" {
                            event(json!({"type":"status","status":"running"}));
                            event(
                                json!({"type":"update","update":{"sessionUpdate":"agent_message_chunk","content":{"type":"text","text":"Rechecked"}}}),
                            );
                        }
                        if ask == "early parent" {
                            end(id);
                        }
                        nested(json!({"type":"update","update":{"sessionUpdate":"agent_message_chunk",
                            "content":{"type":"text","text":"Found it"}}}));
                        nested(json!({"type":"status","status":"completed"}));
                        if ask == "recheck parent" {
                            pending = id.clone();
                            permission(
                                json!("approval"),
                                "ses_here",
                                &json!({"toolCallId":"ses_child:cmd","name":"shell",
                                "kind":"execute","title":"Review: cargo check","rawInput":{"command":"cargo check"},
                                "_meta":{"opencode/child-session":helper()}}),
                            );
                        }
                        continue;
                    }
                    "late permission" | "early permission" | "late foreign" | "early withdraw" | "late form" => {
                        event(json!({"type":"status","status":"running"}));
                        if ask.starts_with("late") {
                            end(id);
                        }
                        if ask == "late form" {
                            question("background form", "ses_here");
                        } else {
                            let call = json!({"toolCallId":"ses_child:cmd","name":"shell","kind":"execute",
                                "title":"Review: cargo check","rawInput":{"command":"cargo check"},
                                "_meta":{"opencode/child-session":helper()}});
                            let session = if ask == "late foreign" { "other" } else { "ses_here" };
                            permission(json!("background permission"), session, &call);
                        }
                        if ask.starts_with("early") {
                            end(id);
                            // A marker after the terminal response makes answering late deterministic.
                            event(json!({"type":"update","update":{"sessionUpdate":"tool_call","toolCallId":"read",
                                "kind":"read","title":"read","rawInput":{"path":"notes"},"status":"completed"}}));
                        }
                        if ask == "early withdraw" {
                            message("$/cancel_request", json!({"requestId":"background permission"}));
                            event(json!({"type":"status","status":"completed"}));
                        }
                        continue;
                    }
                    "start helper" => {
                        event(json!({"type":"status","status":"running"}));
                    }
                    "fail while helper runs" | "fail with new helper" => {
                        if ask == "fail with new helper" {
                            event(json!({"type":"status","status":"running"}));
                        }
                        send(json!({"jsonrpc":"2.0","id":id,
                            "error":{"code":-32003,"message":"Request failed","data":{"errorName":"provider.quota"}}}));
                        event(json!({"type":"update","update":{"sessionUpdate":"agent_message_chunk",
                            "content":{"type":"text","text":"Still here"}}}));
                        event(json!({"type":"status","status":"completed"}));
                        continue;
                    }
                    "background" => {
                        event(json!({"type":"status","status":"running"}));
                        end(id);
                        event(json!({"type":"update","update":{"sessionUpdate":"agent_message_chunk",
                            "content":{"type":"text","text":"All clear"},"_meta":{"opencode/child-session":helper()}}}));
                        event(json!({"type":"status","status":"completed"}));
                        continue;
                    }
                    "stopped child" | "failed child" => {
                        event(json!({"type":"status","status":"running"}));
                        let status = if ask == "failed child" { "failed" } else { "interrupted" };
                        event(json!({"type":"status","status":status}));
                        say("finished");
                    }
                    "steps" => {
                        assert!(children, "Nova did not request helper updates");
                        for (kind, title, input) in [
                            ("execute", "cargo check", json!({"command":"cargo check"})),
                            ("edit", "edit", json!({"path":"file.rs"})),
                            ("search", "grep", json!({"pattern":"enum"})),
                            ("fetch", "webfetch", json!({"url":"https://example.invalid"})),
                        ] {
                            update(
                                json!({"sessionUpdate":"tool_call","toolCallId":kind,"kind":kind,"title":title,"status":"in_progress","rawInput":input}),
                            );
                            update(json!({"sessionUpdate":"tool_call_update","toolCallId":kind,"status":"completed"}));
                        }
                        child(children);
                        say("finished");
                    }
                    "follow helper" | "missing helper" => {
                        assert_eq!(opening["sessionId"], "ses_here");
                        update(json!({"sessionUpdate":"tool_call","toolCallId":"send","kind":"think",
                            "name":"subagent","status":"pending","title":"subagent","rawInput":{}}));
                        update(json!({"sessionUpdate":"tool_call_update","toolCallId":"send","kind":"think",
                            "status":"in_progress","title":"subagent","rawInput":{"description":"Recheck",
                            "prompt":"Any regressions?","agent":"explore","sessionID":"ses_old"}}));
                        if ask == "follow helper" {
                            // OpenCode reuses the old session and sends no session.created.
                            update(json!({"sessionUpdate":"tool_call_update","toolCallId":"send","status":"completed",
                                "rawOutput":{"metadata":{"sessionID":"ses_old","status":"running"}}}));
                        } else {
                            update(json!({"sessionUpdate":"tool_call_update","toolCallId":"send","status":"failed",
                                "content":[{"type":"content","content":{"type":"text","text":"Helper not found"}}]}));
                        }
                    }
                    "resume" => {
                        assert_eq!(opening["sessionId"], "ses_here");
                        assert_eq!(opening["mcpServers"][0]["name"], "nova");
                        assert_eq!(opening["mcpServers"][0]["command"], "fake-mcp");
                        assert!(
                            p["prompt"]
                                .as_array()
                                .unwrap()
                                .iter()
                                .any(|it| it["type"] == "image" && it["mimeType"] == "image/png")
                        );
                        say("resumed")
                    }
                    _ => say(&format!("{model} {effort}")),
                }
                end(id);
            }
            "_session/steering" => {
                assert_eq!(p["sessionId"], "ses_here");
                assert!(!pending.is_null());
                assert_eq!(p["_meta"]["steering"]["idleBehavior"], "promptRequired");
                match p["prompt"][0]["text"].as_str().unwrap() {
                    "late" => reply(id, json!({"outcome":"promptRequired","reason":"noRunningTurn"})),
                    "ambiguous" => reply(id, json!({"outcome":"promptRequired"})),
                    "missing" => return,
                    "unknown" => reply(id, json!({})),
                    "error" => send(json!({"jsonrpc":"2.0","id":id,"error":{"code":-32603,"message":"unclear"}})),
                    text => {
                        reply(id, json!({"outcome":"injected"}));
                        say(text);
                    }
                }
                end(&pending.take());
            }
            "" if id == "background permission" || id == "background form" => {
                let result = &packet["result"];
                let word = result["outcome"]["optionId"].as_str().or(result["action"].as_str()).unwrap_or("cancelled");
                event(json!({"type":"update","update":{"sessionUpdate":"agent_message_chunk",
                    "content":{"type":"text","text":word}}}));
                event(json!({"type":"status","status":"completed"}));
            }
            "" if id == "form" => {
                let result = &packet["result"];
                if result["action"] == "accept" {
                    assert_eq!(result["content"], json!({"q0":"bun","q1":["js","ts"]}));
                }
                say(result["action"].as_str().unwrap());
                end(&pending.take());
            }
            "" if id == "approval" => {
                event(json!({"type":"status","status":"completed"}));
                say(packet["result"]["outcome"]["optionId"].as_str().unwrap_or("cancelled"));
                end(&pending.take())
            }
            "session/cancel" => return,
            other => panic!("unexpected {other}"),
        }
    }
}
