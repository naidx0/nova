//! `nova mcp <folder>`: Nova's tools for one agent. It speaks MCP (lines of JSON-RPC over stdin and stdout) with the
//! agent's program and the ordinary words with the host that owns the folder. It decides nothing: it hands each call and
//! the proof it was started with to the host, and gives back the host's words.
//!
//! No MCP library: four messages are needed, and the Rust SDK brings about forty crates for them.

pub mod client;
pub mod mailbox;
#[doc(hidden)]
#[cfg(feature = "pretend")]
pub mod pretend_post;
pub mod sign_in;

use nova_link::{Local, connect};
use nova_model::{
    Down, Get, Got, Up, Use, Want,
    servers::{AskServer, DirectTool},
    tools::{PROOF, PartKind},
};
use serde::Deserialize;
use serde_json::{Value, json};
use std::{
    collections::HashMap,
    io::{BufRead, Write},
    path::Path,
    process::ExitCode,
    time::Duration,
};
use tokio::{sync::mpsc, time::Instant};
use uuid::Uuid;

/// A folder with other words for agents, each file by its name. Only a test has one.
#[cfg(feature = "pretend")]
pub static OTHERS: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();
/// What agents are told in this file, which is what was built in.
#[cfg_attr(not(feature = "pretend"), expect(unused_variables))]
pub fn words(name: &str, ours: &'static str) -> &'static str {
    #[cfg(feature = "pretend")]
    if let Some(other) = OTHERS.get().and_then(|it| std::fs::read_to_string(it.join(name)).ok()) {
        return other.leak();
    }
    ours
}
/// Every tool as a model gets to see it.
pub const TOOLS: &str = include_str!("tools.json");
/// Those that only the main agent gets.
pub const MORE: &str = include_str!("more.json");
/// What the host says behind the folder about who gets the list.
pub use nova_model::does::{ALONE, AS_YOU, NOVA, PROGRAM, READS, ROOM, refused};
/// The newest version of the protocol that this was tried with. An agent that speaks an older one gets that one.
const PROTOCOL: &str = "2025-11-25";
/// In this one there is no hello any more. Each call stands alone, so a server may keep nothing for the next one.
const NEWEST: &str = "2026-07-28";
const KNOWN: [&str; 4] = ["2024-11-05", "2025-03-26", "2025-06-18", PROTOCOL];
/// How long the host may be away while a call waits.
const AWAY: Duration = Duration::from_secs(10);
/// A longer line is no call of ours.
const LINE: usize = 4 << 20;

/// Runs until the agent's program closes its end.
pub fn program(mut args: impl Iterator<Item = String>) -> ExitCode {
    let Some(folder) = args.next() else {
        eprintln!("mcp <folder>");
        return ExitCode::FAILURE;
    };
    if folder == mailbox::MAILBOX {
        return mailbox::program(&args.collect::<Vec<_>>());
    }
    #[cfg(feature = "pretend")]
    OTHERS.get_or_init(|| Path::new(&folder).join("words"));
    let who: Vec<String> = args.collect();
    let proof = std::env::var(PROOF).unwrap_or_default();
    let (send, lines) = mpsc::unbounded_channel();
    // A thread of its own: reading a line cannot be given up in the middle.
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().split(b'\n') {
            let Ok(line) = line else { return };
            if send.send(line).is_err() {
                return;
            }
        }
    });
    let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build();
    let done = runtime.and_then(|runtime| runtime.block_on(serve(Path::new(&folder), &who, proof, lines)));
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("Nova's tools ended: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn serve(
    folder: &Path,
    who: &[String],
    proof: String,
    mut lines: mpsc::UnboundedReceiver<Vec<u8>>,
) -> std::io::Result<()> {
    let (up, mut down) = connect(Local::of(folder)?, "tools");
    // Our number for a call, and the agent's number for it.
    let mut open: HashMap<u64, (Value, Uuid)> = HashMap::new();
    let mut next = 0;
    let mut away: Option<Instant> = None;
    // Keep the choices the agent actually saw until it asks for a new list.
    let mut direct = Vec::new();
    let mut lists = Vec::new();
    let mut listing = None;
    loop {
        tokio::select! {
            line = lines.recv() => {
                let Some(line) = line else { return Ok(()) };
                if line.trim_ascii().is_empty() {
                    continue;
                }
                match heard(&line, &direct) {
                    Heard::List(id) => {
                        if !proof.is_empty() && lists.is_empty() {
                            next += 1;
                            listing = Some((next, Instant::now() + AWAY));
                            let get = Get::Server(AskServer::List { proof: proof.clone() });
                            let _ = up.send(Up::Get { id: next, get });
                        }
                        lists.push(id);
                    }
                    Heard::Say(answer) => tell(&answer)?,
                    Heard::Call(id, want) => {
                        let call = Uuid::now_v7();
                        next += 1;
                        open.insert(next, (id, call));
                        let it = Use { proof: proof.clone(), id: call, want };
                        let _ = up.send(Up::Get { id: next, get: Get::Use(it) });
                    }
                    Heard::Cancel(id) => {
                        let given_up: Vec<u64> = open.iter().filter(|(_, (it, _))| *it == id).map(|(n, _)| *n).collect();
                        for (_, call) in given_up.iter().filter_map(|n| open.remove(n)) {
                            next += 1;
                            let it = Use { proof: proof.clone(), id: call, want: Want::GaveUp };
                            let _ = up.send(Up::Get { id: next, get: Get::Use(it) });
                        }
                    }
                    Heard::Nothing => {}
                }
            }
            news = down.recv() => match news {
                Some(Down::Got { id, got }) if listing.is_some_and(|(n, _)| n == id) => {
                    direct = match got { Ok(Got::DirectTools(tools)) => tools, _ => vec![] };
                    listing = None;
                }
                Some(Down::Got { id, got }) => {
                    let Some((id, _)) = open.remove(&id) else { continue };
                    let answer = match got {
                        Ok(Got::ToolResult(result)) => json!({"jsonrpc":"2.0","id":id,"result":result.0}),
                        Ok(Got::Used { text, pictures }) => {
                            let mut answer = came(&id, &text, false);
                            if let Some(content) = answer["result"]["content"].as_array_mut() {
                                let picture = |data| json!({"type": "image", "data": data, "mimeType": "image/png"});
                                content.extend(pictures.into_iter().map(picture));
                            }
                            answer
                        }
                        Ok(_) => came(&id, "Nova gave no answer that this version understands.", true),
                        Err(no) => came(&id, &no.words, true),
                    };
                    tell(&answer)?;
                }
                Some(Down::Welcome { .. }) => away = None,
                Some(Down::Bye { .. }) => away = away.or(Some(Instant::now() + AWAY)),
                Some(_) => {}
                None => return Ok(()),
            },
            () = until(listing.map(|(_, end)| end)), if listing.is_some() => {
                direct.clear();
                listing = None;
            }
            () = until(away), if !open.is_empty() => {
                for (_, (id, _)) in open.drain() {
                    let words = "Nova's engine does not answer. It is not known whether this was done: look before you try again.";
                    tell(&came(&id, words, true))?;
                }
            }
        }
        if !lists.is_empty() && listing.is_none() {
            let mut tools = list(who);
            tools.extend(direct.iter().map(|it| it.definition.clone()));
            for id in lists.drain(..) {
                tell(&json!({"jsonrpc":"2.0","id":id,"result":{"tools":tools}}))?;
            }
        }
    }
}

async fn until(at: Option<Instant>) {
    match at {
        Some(at) => tokio::time::sleep_until(at).await,
        None => std::future::pending().await,
    }
}

#[derive(Debug, PartialEq)]
enum Heard {
    Say(Value),
    List(Value),
    Call(Value, Want),
    Cancel(Value),
    Nothing,
}

pub fn list(who: &[String]) -> Vec<Value> {
    let is = |word: &str| who.iter().any(|it| it == word);
    let read = |all: &str| serde_json::from_str::<Vec<Value>>(all).unwrap_or_default();
    let mut all = read(words("tools.json", TOOLS));
    all.extend(if is(NOVA) { read(words("more.json", MORE)) } else { vec![] });
    let words: Vec<_> = who.iter().map(String::as_str).collect();
    all.retain(|tool| !refused(&words, tool["name"].as_str().unwrap_or_default()));
    // A run of a routine works for Nova, and in every project.
    let nova = is(NOVA) || is(ALONE) || is(AS_YOU);
    for given in all.iter_mut().filter_map(|tool| tool["inputSchema"]["properties"].as_object_mut()) {
        given.retain(|_, about| nova || !about["description"].as_str().is_some_and(|it| it.contains("Only for Nova")));
        // Whoever has it need not hear that others do not.
        for about in given.values_mut().filter_map(Value::as_object_mut) {
            let Some(words) = about.get("description").and_then(Value::as_str) else { continue };
            match words.replace("Only for Nova", "").trim_start_matches(['.', ' ']) {
                "" => drop(about.remove("description")),
                words => drop(about.insert("description".into(), words.into())),
            }
        }
    }
    all
}

fn heard(line: &[u8], direct: &[DirectTool]) -> Heard {
    let wrong = |id: &Value, code: i64, message: &str| {
        Heard::Say(json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}))
    };
    if line.len() > LINE {
        return wrong(&Value::Null, -32600, "This is too long.");
    }
    let Ok(line) = serde_json::from_slice::<Value>(line) else {
        return wrong(&Value::Null, -32700, "This is not JSON.");
    };
    let params = &line["params"];
    let (method, id) = (line["method"].as_str(), line.get("id").filter(|id| !id.is_null()));
    let give = |id: &Value, result: Value| Heard::Say(json!({"jsonrpc": "2.0", "id": id, "result": result}));
    match (method, id) {
        (Some("initialize"), Some(id)) => {
            let version = params["protocolVersion"].as_str().filter(|v| KNOWN.contains(v)).unwrap_or(PROTOCOL);
            let me = json!({"name": "nova", "title": "Nova", "version": env!("CARGO_PKG_VERSION")});
            give(id, json!({"protocolVersion": version, "capabilities": {"tools": {}}, "serverInfo": me}))
        }
        (Some("ping"), Some(id)) => give(id, json!({})),
        (Some("tools/list"), Some(id)) => Heard::List(id.clone()),
        (Some("tools/call"), Some(id)) => {
            let name = params["name"].as_str().unwrap_or_default();
            let given = Some(&params["arguments"]).filter(|a| !a.is_null()).cloned().unwrap_or_else(|| json!({}));
            let (name, given) = seldom(name, given);
            let ask = if let Some(it) = direct.iter().find(|it| it.definition["name"] == name) {
                json!({"use_tool":{"tool":it.choice,"arguments":given}})
            } else if name.contains("__") {
                return Heard::Say(came(id, "There is no such tool in this list. Use find_tool to look for it.", true));
            } else {
                json!({name:given})
            };
            match serde_json::from_value(ask) {
                Ok(Want::GaveUp) => wrong(id, -32602, "There is no such tool."),
                Ok(want) => Heard::Call(id.clone(), want),
                // Told to the model, not to its program: it can do better at once.
                Err(e) => {
                    let mut why = e.to_string();
                    // What `show` draws stands in two lists, and this names only the first.
                    if why.ends_with("`cards`") {
                        why += ", `numbers`, `steps`, `choice`, `form`";
                    }
                    Heard::Say(came(id, &format!("This call does not fit the tool: {why}."), true))
                }
            }
        }
        (Some("notifications/cancelled"), _) => Heard::Cancel(params["requestId"].clone()),
        (Some(_), Some(id)) => wrong(id, -32601, "Nova's tools do not know this."),
        _ => Heard::Nothing,
    }
}

/// What is needed so seldom that it has no line of its own in the list: the goal, which `/goal` explains, to forget, and
/// to sort the inbox, which `find` explains. To ask the inbox in SQL is a way to find, and to let the person press something
/// is a way to show.
fn seldom(name: &str, mut given: Value) -> (&str, Value) {
    let blank = |it: &Value| it.as_str().unwrap_or_default().trim().is_empty();
    for its in ["goal", "change", "bring"] {
        if name == "use_tool" && given["tool"] == its {
            return (its, given["arguments"].take());
        }
    }
    if name == "find" && !blank(&given["sql"]) {
        return ("query", given);
    }
    if name == "show" && PartKind::deserialize(&given["as"]).is_ok() {
        return ("part", given);
    }
    if name == "remember" && blank(&given["words"]) && !blank(&given["instead"]) {
        return ("forget", json!({"what": given["instead"]}));
    }
    (name, given)
}

fn came(id: &Value, text: &str, wrong: bool) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": {"content": [{"type": "text", "text": text}], "isError": wrong}})
}

fn tell(line: &Value) -> std::io::Result<()> {
    let mut out = std::io::stdout().lock();
    writeln!(out, "{line}")?;
    out.flush()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use nova_model::tools::When;

    fn heard(line: &[u8]) -> Heard {
        super::heard(line, &[])
    }

    fn said(line: &str) -> Value {
        match heard(line.as_bytes()) {
            Heard::Say(said) => said,
            other => panic!("{other:?}"),
        }
    }

    /// So `examples/fits` of the engine asks with two versions of them. Nobody who got Nova can.
    #[test]
    fn a_test_can_give_an_agent_other_words() {
        let folder = std::env::temp_dir().join(format!("nova-words-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("words")).unwrap();
        std::fs::write(folder.join("words/tools.json"), r#"[{"name": "show", "description": "Other"}]"#).unwrap();
        assert!(list(&[]).len() > 9);
        _ = OTHERS.set(folder.join("words"));
        let is: Vec<_> = list(&[]).into_iter().map(|it| (it["name"].clone(), it["description"].clone())).collect();
        assert_eq!(is, [(json!("show"), json!("Other"))]);
        assert_eq!(words("more.json", MORE), MORE, "what is not there stays");
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn speaks_the_version_the_agent_speaks() {
        let hello = |v: &str| {
            let line = json!({"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {"protocolVersion": v}});
            said(&line.to_string())["result"]["protocolVersion"].as_str().unwrap().to_owned()
        };
        assert_eq!(hello("2025-06-18"), "2025-06-18");
        assert_eq!(hello("2099-01-01"), PROTOCOL);
    }

    #[test]
    fn a_call_becomes_what_is_wanted() {
        let line = r#"{"jsonrpc":"2.0","id":"a","method":"tools/call","params":{"name":"say","arguments":{"to":"9f3ab2","words":"hi","when":"now"}}}"#;
        let want = Want::Say {
            to: "9f3ab2".into(),
            words: "hi".into(),
            when: When::Now,
            wait: false,
            wake: false,
            take: false,
            model: None,
        };
        assert_eq!(heard(line.as_bytes()), Heard::Call(json!("a"), want));
        let line = r#"{"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":"find"}}"#;
        assert_eq!(heard(line.as_bytes()), Heard::Call(json!(1), Want::Find { words: String::new() }));
    }

    #[test]
    fn a_wrong_call_is_told_to_the_model() {
        for (name, given, says) in [
            ("say", json!({"words": "hi"}), "missing field `to`"),
            ("dance", json!({}), "unknown variant `dance`"),
            ("say", json!({"to": "a", "when": "soon"}), "unknown variant `soon`"),
        ] {
            let line = json!({"jsonrpc": "2.0", "id": 5, "method": "tools/call", "params": {"name": name, "arguments": given}});
            let said = said(&line.to_string());
            assert_eq!((said["id"].clone(), said["result"]["isError"].clone()), (json!(5), json!(true)));
            assert!(said["result"]["content"][0]["text"].as_str().unwrap().contains(says), "{said}");
        }
        assert_eq!(said("{")["error"]["code"], -32700);
        assert_eq!(said(r#"{"id":1,"method":"resources/list"}"#)["error"]["code"], -32601);
        assert_eq!(heard(br#"{"method":"notifications/initialized"}"#), Heard::Nothing);
    }

    /// Something of the kind that this argument takes, with everything that it can hold.
    fn given_for(about: &Value) -> Value {
        match (about["enum"].as_array(), about["type"].as_str().unwrap()) {
            (Some(one), _) => one[0].clone(),
            (_, "string") => json!("x"),
            (_, "array") if about["items"]["properties"].is_null() && about["items"]["type"] == "object" => {
                json!([{"x": 1}])
            }
            (_, "integer" | "number") => json!(3),
            (_, "boolean") => json!(true),
            (_, "array") if about["items"].is_null() => json!(["x"]),
            (_, "array") => json!([given_for(&about["items"])]),
            (_, "object") => about["properties"]
                .as_object()
                .unwrap()
                .iter()
                .map(|(name, about)| (name.clone(), given_for(about)))
                .collect(),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn what_is_needed_seldom_has_a_way_without_a_line_in_the_list() {
        let call = |name: &str, given: Value| {
            let line = json!({"id": 1, "method": "tools/call", "params": {"name": name, "arguments": given}});
            match heard(line.to_string().as_bytes()) {
                Heard::Call(_, want) => want,
                other => panic!("{other:?}"),
            }
        };
        let given = json!({"command": "exit 0", "files": ["a"], "at_most": 3});
        let Want::Goal { command, at_most: Some(_), .. } =
            call("use_tool", json!({"tool": "goal", "arguments": given}))
        else {
            panic!()
        };
        assert_eq!(command, "exit 0");
        let sorts = call("use_tool", json!({"tool": "change", "arguments": {"do": "done", "talks": [3]}}));
        assert!(matches!(sorts, Want::Change { does, talks, .. } if does == "done" && talks == [3]));
        let brings = call("use_tool", json!({"tool": "bring", "arguments": {"find": "checkout"}}));
        assert_eq!(brings, Want::Bring { find: "checkout".into() });
        let asks = Want::Query { sql: "help".into(), words: "plums".into() };
        assert_eq!(call("find", json!({"sql": "help", "words": "plums"})), asks);
        assert_eq!(call("find", json!({"sql": " ", "words": "plums"})), Want::Find { words: "plums".into() });
        assert_eq!(call("remember", json!({"instead": "9f3ab2"})), Want::Forget { what: "9f3ab2".into() });
        assert!(matches!(call("remember", json!({"instead": "9f3ab2", "words": "Now so"})), Want::Remember { .. }));
        assert!(matches!(call("use_tool", json!({"tool": "a/goal"})), Want::UseTool { .. }));
        let watches = call("start", json!({"words": "Watch it", "follows": "DESKTOP"}));
        assert!(matches!(watches, Want::Start { follows: Some(it), .. } if it == "DESKTOP"));
    }

    #[test]
    fn an_existing_worktree_can_be_named_by_an_ordinary_session() {
        let tools = list(&[]);
        let start = tools.iter().find(|it| it["name"] == "start").unwrap();
        assert_eq!(start["inputSchema"]["properties"]["copy"]["type"], "boolean");
        assert_eq!(start["inputSchema"]["properties"]["folder"]["type"], "string");
        let given = json!({"start": {"words":"check", "folder":"checkout"}});
        let want: Want = serde_json::from_value(given).unwrap();
        assert_eq!(serde_json::to_value(want).unwrap()["start"]["folder"], "checkout");
    }

    #[test]
    fn a_step_is_named_by_its_number_or_its_id() {
        let line = r#"{"id":1,"method":"tools/call","params":{"name":"plan","arguments":{"steps":[{"words":"a"},{"words":"b","needs":[1,"9f3ab2"]}]}}}"#;
        let Heard::Call(_, Want::Plan { steps, .. }) = heard(line.as_bytes()) else { panic!("no plan") };
        assert_eq!((steps[0].needs.clone(), steps[1].needs.clone()), (None, Some(vec!["1".into(), "9f3ab2".into()])));
    }

    #[test]
    fn in_a_room_the_list_has_only_what_a_guest_may_reach() {
        let names: Vec<_> = list(&[ROOM.into()]).iter().map(|it| it["name"].as_str().unwrap().to_owned()).collect();
        assert_eq!(names, ["find", "read", "show", "tell_person", "ask"]);
        let given = |who: &[String]| {
            list(who).iter().map(|it| it["inputSchema"]["properties"]["project"].is_object()).filter(|it| *it).count()
        };
        assert_eq!((given(&[]), given(&[NOVA.into()])), (0, 4));
        for (word, not) in nova_model::does::NOT_FOR {
            let all = list(&[NOVA.into()]);
            assert!(not.iter().all(|it| all.iter().any(|tool| tool["name"] == *it)), "{word}");
        }
    }

    /// What an agent also could do with its shell, and what it has to read so that it does not. When `read` no longer said
    /// that it takes a web address, a real model took curl each time.
    #[test]
    fn a_tool_that_the_shell_could_replace_says_what_it_does_better() {
        const BETTER: [(&str, &str, &[&str]); 4] = [
            ("curl for a page", "read", &["web address", "curl", "sign-ins"]),
            ("a click by command", "run", &["page", "many steps"]),
            ("open for a page or a file", "open", &["page", "file", "do not see your shell"]),
            ("a server behind a command", "open", &["server that runs on", "do not see your shell"]),
        ];
        let lacks = |said: &str, needs: &[&str]| needs.iter().find(|it| !said.contains(**it)).map(|it| it.to_string());
        let all = list(&[]);
        for (instead, name, needs) in BETTER {
            let said = all.iter().find(|it| it["name"] == name).unwrap()["description"].as_str().unwrap();
            assert_eq!(lacks(said, needs), None, "{name} does not say why it is better than {instead}: {said}");
        }
        let before = "Read a session (its end first), page, lent window, terminal or file by id, name or path.";
        assert_eq!(lacks(before, BETTER[0].2).as_deref(), Some("web address"), "the words with which it went wrong");
    }

    /// Whatever the list says that `show` can draw is something that the host knows, also what one presses.
    #[test]
    fn each_kind_that_can_be_shown_is_known_to_the_host() {
        let all = list(&[]);
        let show = all.iter().find(|it| it["name"] == "show").unwrap();
        let kinds = show["inputSchema"]["properties"]["as"]["enum"].as_array().unwrap();
        let names: Vec<_> = kinds.iter().map(|it| it.as_str().unwrap()).collect();
        assert_eq!(names, ["table", "bar", "line", "pie", "cards", "numbers", "steps", "choice", "form"]);
        for kind in &names {
            let given = json!({"as": kind, "title": "Party", "rows": [["When?"]]});
            let line = json!({"id": 1, "method": "tools/call", "params": {"name": "show", "arguments": given}});
            let Heard::Call(_, want) = heard(line.to_string().as_bytes()) else { panic!("{kind}: not heard") };
            let is = serde_json::to_value(want).unwrap();
            let (_, is) = is.as_object().unwrap().iter().next().unwrap();
            assert_eq!((&is["as"], &is["rows"]), (&json!(kind), &json!([["When?"]])));
        }
        let line = br#"{"id":1,"method":"tools/call","params":{"name":"show","arguments":{"as":"tower"}}}"#;
        let Heard::Say(said) = heard(line) else { panic!("a tower is nothing that one can show") };
        assert!(said.to_string().contains("does not fit"), "{said}");
        // Whoever mistakes the word hears of all that it can be.
        assert!(names.iter().all(|it| said.to_string().contains(it)), "{said}");
    }

    /// Every tool in the list is one that the host knows, with the arguments it knows, and the other way round.
    /// A session that stands alone is for the person, and one word of a plan takes all of it away.
    #[test]
    fn the_list_says_for_whom_a_session_stands_alone_and_when_a_plan_goes() {
        let all = list(&[]);
        let tool = |name: &str| all.iter().find(|it| it["name"] == name).unwrap();
        let alone = &tool("start")["inputSchema"]["properties"]["alone"]["description"];
        assert!(alone.as_str().unwrap().contains("For the person"), "{alone}");
        let plan = &tool("plan")["description"];
        assert!(plan.as_str().unwrap().contains("They want the whole plan gone: removed."), "{plan}");
    }

    #[test]
    fn the_list_and_the_words_are_the_same() {
        let tools = list(&[NOVA.into()]);
        assert_eq!(list(&[]).len() + 4, tools.len(), "only the main agent gets the last four");
        let names: Vec<_> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
        assert_eq!(
            names,
            [
                "find",
                "inbox",
                "find_tool",
                "use_tool",
                "read",
                "run",
                "draw",
                "say",
                "start",
                "plan",
                "open",
                "show",
                "tell_person",
                "borrow",
                "ask",
                "remember",
                "settings",
                "errand",
                "routine",
                "check",
                "app"
            ]
        );
        let start = tools.iter().find(|it| it["name"] == "start").unwrap();
        for word in ["computer", "bring"] {
            assert!(start["inputSchema"]["properties"][word].is_object(), "{word}: {start}");
        }
        // Told by the answer of the tool, so that nobody reads them at each step.
        let told = json!({"step": "x", "after": "x", "drop": true, "folder": "x", "computer": "x", "copy": true, "agent": "x", "model": "x", "effort": "x"});
        for tool in &tools {
            let schema = &tool["inputSchema"];
            let mut given = serde_json::Map::new();
            for (name, about) in schema["properties"].as_object().unwrap() {
                given.insert(name.clone(), given_for(about));
            }
            let name = tool["name"].as_str().unwrap();
            if name == "plan" {
                given["steps"][0].as_object_mut().unwrap().extend(told.as_object().unwrap().clone());
                given.insert("change".into(), true.into());
            }
            // With `sql` it is another want: see `what_is_needed_seldom_has_a_way_without_a_line_in_the_list`.
            if name == "find" {
                assert!(given.remove("sql").is_some());
            }
            let want: Want = serde_json::from_value(json!({name: given})).unwrap();
            // Whatever was given is in what came of it, and nothing else is.
            assert_eq!(serde_json::to_value(&want).unwrap()[name], Value::Object(given), "{name}");
            let least: serde_json::Map<String, Value> = schema["required"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|n| (n.as_str().unwrap().into(), given_for(&schema["properties"][n.as_str().unwrap()])))
                .collect();
            serde_json::from_value::<Want>(json!({name: least})).unwrap();
        }
    }
}
