//! A server that costs nothing, for tests and walks: `pretend-server <folder> [mail] [http]`. It speaks MCP over its input
//! and output, or as an address whose number it writes to `<folder>/port`.
//!
//! `<folder>/behave` says, a word a line and looked at each time, how it goes wrong: `hang-start`, `die-start`,
//! `hang-call`, `die-call`, `slow-call` (says that it is still at it), `leak` (complains with its key), `more` (one more
//! tool), `events` (an address answers with a stream). `<folder>/log` has a line for each start, tool and end.
//! `<folder>/tools.json` can give it a longer list, and `<folder>/answers.json` what those say: by the name of the tool, or
//! by that and what it is asked about (`list_comments PAY-12`).
//!
//! What a listed `create_comment` was told stands in `<folder>/comments`, and in the list of comments from then on. A listed
//! tool that sets a state writes it into `<folder>/states.json`, and every answer about that thing says it from then on.
//! `behave` knows `refuses` for both, `hangs-up` (it is there, and nobody hears so), `hangs-up-first` (it is not),
//! `same-port` (an address that is started again has the one it had; `<folder>/page.html` is what a browser gets there),
//! `only-says` (it is not, and the answer does not say so) and `hang-write`.
//!
//! With `mail` its mailbox is `<folder>/mail.json`: a list of `id`, `from`, `subject`, `text`, and `unread` unless false. What
//! is sent stands in `<folder>/sent`, a line each. `behave` knows `sent-but-dies`, `refuses` for that.

use serde_json::{Value, json};
use std::{
    fs::{self, OpenOptions},
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::PathBuf,
    process::exit,
    thread::sleep,
    time::Duration,
};

pub struct PretendServer {
    folder: PathBuf,
    mail: bool,
    basket: std::cell::RefCell<String>,
    /// This call gets no answer.
    cut: std::cell::Cell<bool>,
}

pub fn run(args: &[String]) {
    let Some(folder) = args.first().map(PathBuf::from) else { return };
    let has = |word: &str| args.iter().any(|arg| arg == word);
    let me = PretendServer { folder, mail: has("mail"), basket: Default::default(), cut: Default::default() };
    me.log(&format!("start in {}", std::env::current_dir().unwrap_or_default().display()));
    if has("http") {
        me.listen();
        return;
    }
    me.fails("start");
    for line in std::io::stdin().lock().lines().map_while(Result::ok) {
        let Ok(line) = serde_json::from_str::<Value>(&line) else { continue };
        let still = |line: &Value| {
            let mut out = std::io::stdout().lock();
            _ = writeln!(out, "{line}").and_then(|()| out.flush());
        };
        if let Some(answer) = me.answer(&line, &std::env::var("TOKEN").unwrap_or_default(), still) {
            still(&answer);
        }
    }
    me.log("end");
}

/// They are on the same issue or page.
fn about_the_same(said: &Value, given: &Value) -> bool {
    ["issueId", "page_id"].iter().all(|name| said["told"][name] == given[name])
}

/// Everything that was set since says so, wherever it stands in this answer.
fn stand(it: &mut Value, states: &Value, kinds: &Value) {
    if let Some(all) = it.as_array_mut() {
        all.iter_mut().for_each(|it| stand(it, states, kinds));
    }
    let Some(one) = it.as_object_mut() else { return };
    let id = ["shortId", "id", "discussion_id"].iter().find_map(|name| states.get(one.get(*name)?.as_str()?));
    if let Some(state) = id {
        let kind = kinds.as_array().into_iter().flatten().find(|it| it["name"] == *state).map(|it| &it["type"]);
        for (name, now) in [("status", Some(state)), ("resolved", Some(state)), ("statusType", kind)] {
            if let (Some(had), Some(now)) = (one.get_mut(name), now) {
                *had = now.clone();
            }
        }
    }
    one.values_mut().for_each(|it| stand(it, states, kinds));
}

impl PretendServer {
    fn log(&self, words: &str) {
        let log = OpenOptions::new().create(true).append(true).open(self.folder.join("log"));
        _ = log.and_then(|mut log| writeln!(log, "{words}"));
    }

    fn is(&self, word: &str) -> bool {
        fs::read_to_string(self.folder.join("behave")).is_ok_and(|all| all.lines().any(|line| line == word))
    }

    fn fails(&self, at: &str) {
        if self.is("leak") {
            eprintln!("cannot sign in with {}", std::env::var("TOKEN").unwrap_or_default());
            exit(3);
        }
        if self.is(&format!("die-{at}")) {
            eprintln!("no room left");
            exit(3);
        }
        if self.is(&format!("load-{at}")) {
            for n in 1..=14 {
                eprintln!("Downloading package {n}/14...");
                sleep(Duration::from_millis(250));
            }
        }
        while self.is(&format!("hang-{at}")) {
            sleep(Duration::from_millis(20));
        }
    }

    fn answer(&self, line: &Value, key: &str, still: impl Fn(&Value)) -> Option<Value> {
        let id = line.get("id")?;
        let params = &line["params"];
        let result = match line["method"].as_str()? {
            "initialize" => json!({"protocolVersion": params["protocolVersion"], "capabilities": {"tools": {}},
                "serverInfo": {"name": "pretend", "version": "1"}}),
            "tools/list" => json!({"tools": self.tools()}),
            "tools/call" => {
                let (name, given) = (params["name"].as_str().unwrap_or_default(), &params["arguments"]);
                self.log(&format!("call {name} {given}"));
                self.fails("call");
                if self.is("slow-call") {
                    for n in 0..12 {
                        sleep(Duration::from_millis(250));
                        let params = json!({"progressToken": params["_meta"]["progressToken"], "progress": n});
                        still(&json!({"jsonrpc": "2.0", "method": "notifications/progress", "params": params}));
                    }
                }
                let (text, wrong) = match self.call(name, given, key) {
                    Ok(text) => (text, false),
                    Err(text) => (text, true),
                };
                json!({"content": [{"type": "text", "text": text}], "isError": wrong})
            }
            _ => return Some(json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": "What?"}})),
        };
        Some(json!({"jsonrpc": "2.0", "id": id, "result": result}))
    }

    fn extra(&self) -> Vec<Value> {
        fs::read(self.folder.join("tools.json"))
            .ok()
            .and_then(|file| serde_json::from_slice(&file).ok())
            .unwrap_or_default()
    }

    fn tools(&self) -> Vec<Value> {
        if self.is("only-listed") {
            return self.extra();
        }
        let tool = |name: &str, about: &str, reads: bool, needs: &[&str]| {
            let all: serde_json::Map<String, Value> =
                needs.iter().map(|name| ((*name).to_owned(), json!({"type": "string"}))).collect();
            json!({"name": name, "description": about, "annotations": {"readOnlyHint": reads},
                "inputSchema": {"type": "object", "properties": all, "required": needs}})
        };
        let mut all = vec![
            tool("find", "Finds something in the shop.", true, &["what"]),
            tool("buy", "Buys something in the shop.\nIt costs money.", false, &["what"]),
            tool("key", "Says whether the key is right.", true, &[]),
        ];
        if self.is("more") {
            all.push(tool("gift", "Gives something away.", false, &["what"]));
        }
        if self.is("basket") {
            all.push(tool("put", "Put something in the basket.", false, &["what"]));
            all.push(tool("last", "Read the last thing in the basket.", true, &[]));
        }
        all.extend(self.extra());
        if self.mail {
            let mut search = tool("search_emails", "Searches mail.", true, &["query"]);
            search["inputSchema"]["properties"]["maxResults"] = json!({"type": "integer"});
            let send = tool("send_email", "Sends a mail to anyone.", false, &["to", "subject", "body"]);
            let reply = tool("reply_to_email", "Answers a mail.", false, &["messageId", "body"]);
            all = vec![search, tool("read_email", "One whole mail.", !self.is("marks"), &["messageId"]), send, reply];
            all.push(tool("delete_email", "Deletes a mail.", false, &["messageId"]));
        }
        all
    }

    fn told(&self, name: &str, given: &Value) -> Option<String> {
        let all: Value = serde_json::from_slice(&fs::read(self.folder.join("answers.json")).ok()?).ok()?;
        let about = given.as_object()?.values().filter(|it| it.is_string() || it.is_number()).map(|it| {
            let value = it.as_str().map_or_else(|| it.to_string(), str::to_owned);
            &all[format!("{name} {value}")]
        });
        let mut one = about.chain([&all[name]]).find(|it| !it.is_null())?.clone();
        // New messages are on the first page only.
        if name.contains("comments") && !["after", "start_cursor", "cursor"].iter().any(|key| given.get(*key).is_some())
        {
            let lines = fs::read_to_string(self.folder.join("comments")).unwrap_or_default();
            let said = lines.lines().filter_map(|line| serde_json::from_str::<Value>(line).ok());
            let said = said.filter(|it| about_the_same(it, given));
            if let Some(groups) = one.get_mut("discussions").and_then(Value::as_array_mut) {
                for it in said {
                    if let Some(group) = groups.iter_mut().find(|group| group["id"] == it["discussion_id"])
                        && let Some(list) = group["comments"].as_array_mut()
                    {
                        list.push(it);
                    }
                }
            } else {
                let list = if one.is_array() { Some(&mut one) } else { one.get_mut("results") };
                if let Some(list) = list.and_then(Value::as_array_mut) {
                    list.extend(said);
                }
            }
        }
        stand(&mut one, &self.states(), &all["list_issue_statuses"]);
        Some(one.as_str().map_or_else(|| one.to_string(), Into::into))
    }

    /// Somebody changes something there.
    fn writes(&self, does: impl FnOnce() -> std::io::Result<()>) -> Result<String, String> {
        if self.is("refuses") {
            return Err("You may only read here".into());
        }
        if self.is("only-says") {
            return Ok("This needs another plan.".into());
        }
        self.cut.set(self.is("hangs-up") || self.is("hangs-up-first"));
        if !self.is("hangs-up-first") {
            does().map_err(|e| e.to_string())?;
        }
        while self.is("hang-write") {
            sleep(Duration::from_millis(20));
        }
        Ok("Done".into())
    }

    fn comment(&self, given: &Value) -> std::io::Result<()> {
        let rich = &given["rich_text"][0]["text"]["content"];
        let words = if rich.is_string() { rich } else { &given["body"] };
        let at = chrono::Utc::now().to_rfc3339();
        let it = json!({"id": at, "body": words, "text": words, "createdAt": at, "created_time": at,
            "author": {"id": "me", "name": "Me"}, "created_by": {"id": "me"}, "told": given,
            "parentId": given["parentId"], "discussion_id": given["discussion_id"]});
        let all = OpenOptions::new().create(true).append(true).open(self.folder.join("comments"));
        all.and_then(|mut all| writeln!(all, "{it}"))
    }

    fn states(&self) -> Value {
        let all = fs::read(self.folder.join("states.json")).ok().and_then(|all| serde_json::from_slice(&all).ok());
        all.unwrap_or_else(|| json!({}))
    }

    fn sets(&self, given: &Value) -> std::io::Result<()> {
        let one = |names: [&str; 3]| names.into_iter().map(|name| &given[name]).find(|it| !it.is_null());
        let id = one(["id", "issueId", "discussion_id"]).and_then(Value::as_str).unwrap_or("a new one");
        let mut all = self.states();
        all[id] = one(["state", "status", "resolved"]).cloned().unwrap_or_default();
        fs::write(self.folder.join("states.json"), all.to_string())
    }

    fn call(&self, name: &str, given: &Value, key: &str) -> Result<String, String> {
        let part = given.as_object().into_iter().flat_map(|it| it.values()).filter_map(Value::as_str);
        if self.is("refuse-one") && part.into_iter().any(|value| value == "denied") {
            return Err("You cannot read this group".into());
        }
        if let Some(told) = self.told(name, given) {
            return Ok(told);
        }
        let text = |name: &str| given[name].as_str().unwrap_or_default();
        match name {
            "put" if self.is("basket") => {
                *self.basket.borrow_mut() = text("what").into();
                Ok("Done".into())
            }
            "last" if self.is("basket") => Ok(format!("Basket: {}", self.basket.borrow())),
            "find" | "buy" | "gift" => Ok(format!("{name}: {}", text("what"))),
            "key" if key.ends_with("s3cret-0123456789") => Ok("The key is right".into()),
            "key" => Err("The key is wrong".into()),
            "search_emails" if self.mail => {
                let all = fs::read(self.folder.join("mail.json")).unwrap_or_default();
                let mut all: Vec<Value> = serde_json::from_slice(&all).unwrap_or_default();
                all.retain(|mail| mail["unread"] != false);
                Ok(Value::from(all).to_string())
            }
            "read_email" if self.mail => {
                let all = fs::read(self.folder.join("mail.json")).unwrap_or_default();
                let all: Vec<Value> = serde_json::from_slice(&all).unwrap_or_default();
                let mut one = all.into_iter().find(|one| one["id"] == given["messageId"]).ok_or("It is gone")?;
                if one["whole"].is_string() {
                    one["text"] = one["whole"].take();
                }
                Ok(one.to_string())
            }
            "reply_to_email" if self.mail && self.is("refuses") => Err("The mailbox is full".into()),
            "reply_to_email" if self.mail => {
                let sent = OpenOptions::new().create(true).append(true).open(self.folder.join("sent"));
                let said = sent.and_then(|mut sent| writeln!(sent, "{} {}", text("messageId"), text("body")));
                if self.is("sent-but-dies") {
                    exit(3);
                }
                said.map(|()| "Sent".into()).map_err(|e| e.to_string())
            }
            _ if name.ends_with("comment") => self.writes(|| self.comment(given)),
            "save_issue" | "update_issue" | "notion-set-discussion-resolved" => self.writes(|| self.sets(given)),
            _ => {
                let Some(tool) = self.extra().into_iter().find(|t| t["name"] == name) else {
                    return Err("There is no such tool".into());
                };
                let schema = &tool["inputSchema"];
                if let Some(required) = schema["required"].as_array()
                    && required.iter().any(|key| !given[key.as_str().unwrap_or_default()].is_string())
                {
                    return Err("An argument is missing.".into());
                }
                Ok("Done".into())
            }
        }
    }

    /// One call after another, each on a line of its own.
    fn listen(&self) {
        // One that has a place of its own, as the server of a project does.
        let at =
            fs::read_to_string(self.folder.join("port")).ok().filter(|_| self.is("same-port")).unwrap_or("0".into());
        let Ok(door) = TcpListener::bind(format!("127.0.0.1:{at}")) else { return };
        let port = door.local_addr().map(|at| at.port()).unwrap_or_default();
        // For whoever started it and has to end it.
        _ = fs::write(self.folder.join("runs"), std::process::id().to_string());
        let new = self.folder.join("port.new");
        _ = fs::write(&new, port.to_string()).and_then(|()| fs::rename(&new, self.folder.join("port")));
        for stream in door.incoming().map_while(Result::ok) {
            let mut stream = BufReader::new(stream);
            let (mut head, mut size) = (String::new(), 0);
            while stream.read_line(&mut head).is_ok_and(|n| n > 2) {}
            let of = |name: &str| {
                let is = |line: &&str| line.split(':').next().is_some_and(|had| had.eq_ignore_ascii_case(name));
                head.lines().find(is).and_then(|line| Some(line.split_once(':')?.1.trim().to_owned()))
            };
            if let Some(n) = of("content-length").and_then(|n| n.parse().ok()) {
                size = n;
            }
            let mut body = vec![0; size];
            if stream.read_exact(&mut body).is_err() {
                continue;
            }
            let line: Value = serde_json::from_slice(&body).unwrap_or_default();
            let (key, hello) = (of("authorization").unwrap_or_default(), line["method"] == "initialize");
            let page = fs::read_to_string(self.folder.join("page.html")).ok().filter(|_| head.starts_with("GET "));
            let answer = if let Some(page) = page {
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{page}",
                    page.len()
                )
            } else if !key.ends_with("s3cret-0123456789") {
                "HTTP/1.1 401 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
            } else if !hello && of("mcp-session-id").as_deref() != Some("one") {
                "HTTP/1.1 400 No\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
            } else if let Some(answer) = self.answer(&line, &key, |_| ()) {
                let (kind, body) = if self.is("events") {
                    let first = json!({"jsonrpc": "2.0", "id": 900, "method": "ping"});
                    let first = if hello { String::new() } else { format!("event: message\ndata: {first}\n\n") };
                    ("text/event-stream", format!(": hi\n\n{first}event: message\ndata: {answer}\n\n"))
                } else {
                    ("application/json", answer.to_string())
                };
                let size = body.len();
                format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: {kind}\r\nMcp-Session-Id: one\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}"
                )
            } else {
                "HTTP/1.1 202 Yes\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".into()
            };
            if !self.cut.take() {
                _ = stream.get_mut().write_all(answer.as_bytes());
            }
        }
    }
}
