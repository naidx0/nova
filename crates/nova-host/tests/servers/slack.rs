//! Slack, as it describes its calls for everybody, made up on this computer: the sign-in of a program without a secret,
//! an answer that says no with a status that says yes, and a talk that one finds only by searching.
use super::{came::came, *};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use flate2::{Compression, read::GzEncoder};
use nova_model::servers::Login;
use ring::digest::{SHA256, digest};
use serde_json::Value;
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
};
use url::{Url, form_urlencoded};

const ME: &str = "U0000ME";
const READS: &str = "search:read,im:history,mpim:history,channels:history,groups:history,im:read,mpim:read,channels:read,groups:read,users:read";

#[derive(Default)]
struct There {
    /// The number of the person's own app there. Without one it is the made-up one of Nova.
    app: String,
    challenge: String,
    back: String,
    /// Channel, thread, who, when, words.
    said: Vec<(String, String, String, String, String)>,
    calls: Vec<(String, HashMap<String, String>)>,
    /// So many sign-ins and renewals. The last one alone is good.
    grants: usize,
    rights: String,
    /// The one that is good now has run out.
    over: bool,
    /// Its keys never run out, and none is given for the time after.
    stays: bool,
    /// The person took Nova out there.
    out: bool,
    /// Asked too often: so many calls of this name hear that.
    busy: Option<(String, usize)>,
    /// So many bytes of what was found, and so many that went over the line for it.
    found: (usize, usize),
}

struct Slack {
    at: String,
    /// In no word of what it gives.
    secret: String,
    now: i64,
    there: Mutex<There>,
}

impl There {
    fn app(&self) -> &str {
        if self.app.is_empty() { "pretend-nova" } else { &self.app }
    }
}

impl Slack {
    async fn open() -> Arc<Self> {
        let port = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let it = Arc::new(Self {
            at: format!("http://{}/slack", port.local_addr().unwrap()),
            secret: uuid::Uuid::now_v7().simple().to_string(),
            now: std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs() as i64,
            there: Mutex::default(),
        });
        let me = it.clone();
        tokio::spawn(async move {
            while let Ok((stream, _)) = port.accept().await {
                tokio::spawn(me.clone().answer(stream));
            }
        });
        it
    }

    fn there(&self) -> std::sync::MutexGuard<'_, There> {
        self.there.lock().unwrap()
    }

    /// Somebody writes, so many minutes ago. It gives what the message is called.
    fn says(&self, channel: &str, thread: &str, who: &str, minutes: i64, words: &str) -> String {
        let mut there = self.there();
        let ts = format!("{}.{:06}", self.now - minutes * 60, there.said.len());
        there.said.push((channel.into(), thread.into(), who.into(), ts.clone(), words.into()));
        ts
    }

    fn times(&self, method: &str) -> usize {
        self.there().calls.iter().filter(|it| it.0 == method).count()
    }

    async fn answer(self: Arc<Self>, stream: TcpStream) {
        let mut stream = BufReader::new(stream);
        let mut first = String::new();
        stream.read_line(&mut first).await.unwrap();
        let Some(path) = first.split_whitespace().nth(1).map(str::to_owned) else { return };
        let (mut length, mut bearer, mut zips) = (0, String::new(), false);
        loop {
            let mut line = String::new();
            if stream.read_line(&mut line).await.unwrap() == 0 {
                return;
            }
            let Some((name, value)) = line.split_once(':') else { break };
            match name.to_ascii_lowercase().as_str() {
                "content-length" => length = value.trim().parse().unwrap(),
                "authorization" => bearer = value.trim().trim_start_matches("Bearer ").to_owned(),
                "accept-encoding" => zips = value.contains("gzip"),
                _ => {}
            }
        }
        let mut body = vec![0; length];
        stream.read_exact(&mut body).await.unwrap();
        assert!(first.starts_with("POST "), "{first}");
        let method = path.strip_prefix("/slack/api/").unwrap_or_else(|| panic!("nobody asks for {path}"));
        let form: HashMap<_, _> = form_urlencoded::parse(&body).into_owned().collect();
        let (status, said) = self.call(method, &bearer, form);
        let (raw, wait) = (said.to_string(), if status == 429 { "Retry-After: 60\r\n" } else { "" });
        // As the real one: zipped only when that is asked for, and what is short never.
        let mut body = raw.clone().into_bytes();
        if zips && raw.len() > 100 {
            body.clear();
            std::io::copy(&mut GzEncoder::new(raw.as_bytes(), Compression::default()), &mut body).unwrap();
        }
        if method == "search.messages" {
            let found = &mut self.there().found;
            *found = (found.0 + raw.len(), found.1 + body.len());
        }
        let http = format!(
            "HTTP/1.1 {status} Answer\r\n{wait}Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            body.len()
        );
        _ = stream.get_mut().write_all(&[http.as_bytes(), &body].concat()).await;
    }

    fn call(&self, method: &str, bearer: &str, form: HashMap<String, String>) -> (u16, Value) {
        let mut there = self.there();
        there.calls.push((method.into(), form.clone()));
        let no = |why: &str| (200, json!({"ok": false, "error": why}));
        if method == "oauth.v2.access" {
            assert!(bearer.is_empty() && form["client_id"] == there.app(), "{form:?}");
            assert!(!form.contains_key("client_secret") && !form.contains_key("resource"));
            let token = |n: usize| format!("xoxe.xoxp-{}-{n}", self.secret);
            if form.get("grant_type").map(String::as_str) == Some("refresh_token") {
                if there.out || form["refresh_token"] != format!("xoxe-{}-{}", self.secret, there.grants) {
                    return no("invalid_refresh_token");
                }
                (there.grants, there.over) = (there.grants + 1, false);
                let n = there.grants;
                return (
                    200,
                    json!({"ok": true, "access_token": token(n), "token_type": "user", "expires_in": 43200,
                    "refresh_token": format!("xoxe-{}-{n}", self.secret)}),
                );
            }
            assert!(form["code"] == "a-code" && form["redirect_uri"] == there.back);
            let proof = URL_SAFE_NO_PAD.encode(digest(&SHA256, form["code_verifier"].as_bytes()));
            assert_eq!(proof, there.challenge);
            (there.grants, there.over, there.out) = (there.grants + 1, false, false);
            let n = there.grants;
            let mut user = json!({"id": ME, "scope": there.rights, "access_token": token(n), "token_type": "user"});
            if !there.stays {
                user["expires_in"] = json!(43200);
                user["refresh_token"] = json!(format!("xoxe-{}-{n}", self.secret));
            }
            let team = json!({"id": "T1", "name": "Acme"});
            return (200, json!({"ok": true, "app_id": "A1", "team": team, "authed_user": user}));
        }
        if there.out {
            return no("token_revoked");
        }
        if bearer != format!("xoxe.xoxp-{}-{}", self.secret, there.grants) {
            return no("invalid_auth");
        }
        if there.over {
            return no("token_expired");
        }
        if let Some((name, left)) = there.busy.as_mut().filter(|it| it.0 == method && it.1 > 0) {
            assert_eq!(name, method);
            *left -= 1;
            return (429, json!({"ok": false, "error": "ratelimited"}));
        }
        let shown = |it: &(String, String, String, String, String)| {
            let (channel, thread, who, ts, words) = it;
            let mut link = format!("https://acme.slack.com/archives/{channel}/p{}", ts.replace('.', ""));
            if !thread.is_empty() {
                link += &format!("?thread_ts={thread}&cid={channel}");
            }
            let name = match channel.as_str() {
                "C00DESIGN" => "design",
                "D0000BOT" => "U0000BOT",
                _ => "U0000ADA",
            };
            let direct = channel.starts_with('D');
            json!({"type": if direct { "im" } else { "message" }, "user": who, "username": "somebody", "ts": ts, "text": words,
                "permalink": link, "channel": {"id": channel, "name": name, "is_im": direct}})
        };
        let is_in = |it: &(String, String, String, String, String), thread: &str| {
            if thread.is_empty() { it.1.is_empty() } else { it.1 == thread || it.3 == thread }
        };
        let all = &there.said;
        let list = match method {
            "auth.test" => return (200, json!({"ok": true, "user_id": ME, "team": "Acme"})),
            "users.info" => {
                let (name, robot) = match form["user"].as_str() {
                    "U0000ADA" => ("Ada Byron", false),
                    "U000GRACE" => ("Grace", false),
                    "U0000BOT" => ("Builds", true),
                    ME => ("Me", false),
                    _ => return no("user_not_found"),
                };
                let user = json!({"id": form["user"], "name": "x", "is_bot": robot, "profile": {"display_name": name}});
                return (200, json!({"ok": true, "user": user}));
            }
            "users.conversations" => {
                let all = json!([{"id": "C00DESIGN", "name": "design", "purpose": {"value": "How it looks"}},
                    {"id": "D0000ADA", "is_im": true, "user": "U0000ADA"}]);
                return (200, json!({"ok": true, "channels": all}));
            }
            "search.messages" => {
                let (what, _) = form["query"].split_once(" after:").unwrap_or((&form["query"], ""));
                let mine = |it: &(String, String, String, String, String)| {
                    let thread = if it.1.is_empty() { &it.3 } else { &it.1 };
                    all.iter().any(|one| one.0 == it.0 && one.2 == ME && (one.1 == *thread || one.3 == *thread))
                };
                let named = format!("<@{ME}>");
                let fits = |it: &&(String, String, String, String, String)| match what {
                    "to:me" => it.0.starts_with('D') && it.2 != ME,
                    "from:me" => it.2 == ME,
                    _ if what == format!("with:{named}") => it.0.starts_with('D') || (it.2 != ME && mine(it)),
                    _ => it.4.contains(what),
                };
                let mut found: Vec<_> = all.iter().filter(fits).collect();
                found.sort_by(|a, b| b.3.cmp(&a.3));
                let total = found.len();
                let found: Vec<_> = found.into_iter().take(form["count"].parse().unwrap()).map(shown).collect();
                return (200, json!({"ok": true, "messages": {"total": total, "matches": found}}));
            }
            "conversations.history" => all.iter().filter(|it| it.0 == form["channel"] && is_in(it, "")),
            "conversations.replies" => {
                let all: Vec<_> = all.iter().filter(|it| it.0 == form["channel"] && is_in(it, &form["ts"])).collect();
                return (200, json!({"ok": true, "messages": all.into_iter().map(shown).collect::<Vec<_>>()}));
            }
            "chat.postMessage" => {
                if !there.rights.contains("chat:write") {
                    return no("missing_scope");
                }
                let thread = form.get("thread_ts").cloned().unwrap_or_default();
                let ts = format!("{}.{:06}", self.now, there.said.len());
                there.said.push((form["channel"].clone(), thread, ME.into(), ts, form["text"].clone()));
                return (200, json!({"ok": true}));
            }
            other => panic!("nobody told Nova of {other}"),
        };
        (200, json!({"ok": true, "messages": list.map(shown).collect::<Vec<_>>()}))
    }

    async fn add(&self, w: &mut Window, at: &Path) -> ServerId {
        let mut one = json!({"url": format!("{}/api", self.at)});
        if let Some(app) = Some(self.there().app.clone()).filter(|it| !it.is_empty()) {
            one["oauth"] = json!({"clientId": app});
        }
        let config = json!({"mcpServers": {"slack": one}});
        let id = add(at, &config.to_string()).await.unwrap()[0];
        fails(w, id, "Sign in").await;
        assert_eq!(
            (w.servers[&id].login, self.there().calls.len()),
            (Some(Login::Needed), 0),
            "nothing before a press"
        );
        id
    }

    /// The person presses Connect. This is where the browser would come back to.
    async fn visit(&self, at: &Path, id: ServerId, rights: &str) -> Url {
        let mut raw = Raw::open(at).await;
        raw.say(&Up::Get { id: 7, get: Get::Server(AskServer::SignIn { server: id }) });
        let url = loop {
            match raw.hear().await {
                Down::Got { got: Ok(Got::Visit(url)), .. } => break Url::parse(&url.0).unwrap(),
                Down::Got { got: Err(no), .. } => panic!("could not sign in: {}", no.words),
                _ => {}
            }
        };
        assert_eq!(url.path(), "/slack/oauth/v2/authorize");
        let query: HashMap<_, _> = url.query_pairs().into_owned().collect();
        assert_eq!((&*query["client_id"], &*query["user_scope"]), (self.there().app(), rights));
        // Nova is no robot there, and asks for nothing that one would have.
        assert!(!query.contains_key("scope") && !query.contains_key("resource"));
        assert!(query["code_challenge_method"] == "S256" && !query.contains_key("code_verifier"));
        assert!(query["redirect_uri"].starts_with("http://localhost:"), "Slack takes no number: {url}");
        let mut there = self.there();
        (there.challenge, there.back) = (query["code_challenge"].clone(), query["redirect_uri"].clone());
        there.rights = rights.into();
        let mut back = Url::parse(&there.back).unwrap();
        back.query_pairs_mut().append_pair("code", "a-code").append_pair("state", &query["state"]);
        back
    }

    async fn allow(&self, back: &Url) {
        let port = back.port().unwrap();
        let mut stream = TcpStream::connect(("127.0.0.1", port)).await.unwrap();
        let line = format!("GET /?{} HTTP/1.1\r\nHost: localhost:{port}\r\n\r\n", back.query().unwrap());
        stream.write_all(line.as_bytes()).await.unwrap();
        let mut said = String::new();
        stream.read_to_string(&mut said).await.unwrap();
        assert!(said.starts_with("HTTP/1.1 200 "), "{said}");
    }

    async fn connected(&self, w: &mut Window, at: &Path) -> ServerId {
        let id = self.add(w, at).await;
        let back = self.visit(at, id, READS).await;
        self.allow(&back).await;
        works(w, id).await;
        assert_eq!((w.servers[&id].login, w.servers[&id].apart), (Some(Login::Saved), true));
        id
    }

    /// The same service through another app.
    async fn connected_anew(&self, w: &mut Window, at: &Path) -> ServerId {
        let config = json!({"mcpServers": {"slack": {"url": format!("{}/api", self.at),
            "oauth": {"clientId": self.there().app}}}});
        let id = add(at, &config.to_string()).await.unwrap()[0];
        fails(w, id, "Sign in").await;
        let back = self.visit(at, id, READS).await;
        self.allow(&back).await;
        works(w, id).await;
        id
    }

    async fn looks(&self, w: &mut Window) {
        let before = self.times("search.messages");
        w.until("two more looks", |_| self.times("search.messages") > before + 8).await;
    }
}

fn cards(w: &Window) -> Vec<(&str, &str, &str)> {
    came(w, "slack").into_iter().map(|it| (&*it.from, &*it.title, &*it.why)).collect()
}

pub(super) async fn talks(w: &mut Window, words: &str) -> Vec<brain::Talk> {
    page(w, brain::Look { words: words.into(), count: 20, ..brain::Look::default() }).await
}

async fn page(w: &mut Window, look: brain::Look) -> Vec<brain::Talk> {
    let had = w.got.len();
    w.send(Up::Get { id: 70, get: Get::Inbox(brain::AskBrain::Now) });
    w.send(Up::Get { id: 71, get: Get::Inbox(brain::AskBrain::Look(look)) });
    w.until("the inbox", |w| w.got.len() > had + 1).await;
    let found = w.got.iter().rev().find_map(|it| match it {
        Got::Inbox(brain::GotBrain::Stream(it)) => Some(it.talks.clone()),
        _ => None,
    });
    found.unwrap()
}

/// The window asks for a look and for the list at once, and both look at the cards. The one that began before these came was
/// over last, and all three went to Done with their cards still open.
#[tokio::test]
async fn a_look_that_is_over_late_puts_nothing_away_that_came_meanwhile() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let slack = Slack::open().await;
    slack.connected(&mut w, at).await;
    let [late, held] = ["slow-cards", "held-cards"].map(|it| at.join(it));
    std::fs::write(&late, "").unwrap();
    let look = || Get::Inbox(brain::AskBrain::Look(brain::Look { count: 20, ..brain::Look::default() }));
    let had = w.got.len();
    w.send(Up::Get { id: 80, get: look() });
    w.until("one saw the cards", |_| held.exists()).await;
    slack.says("D0000ADA", "", "U0000ADA", 9, "Is the paper 300 g?");
    slack.says("C00DESIGN", "", "U000GRACE", 7, &format!("Can <@{ME}> look at the plan?"));
    w.until("two wait", |w| came(w, "slack").len() == 2).await;
    // Nova looks by itself, too, and which of them is held is not ours to say. Another one has to see both meanwhile.
    w.send(Up::Get { id: 81, get: Get::Inbox(brain::AskBrain::Now) });
    let mut asked = 2;
    let both = |w: &Window| {
        let of = |it: &brain::Stream| it.talks.iter().filter(|it| it.card.is_some()).count() == 2;
        w.got.iter().any(|it| matches!(it, Got::Inbox(brain::GotBrain::Stream(it)) if of(it)))
    };
    while !both(&w) {
        assert!(asked < 100, "no other look saw them");
        w.send(Up::Get { id: 80 + asked, get: look() });
        asked += 1;
        w.wait(100).await;
    }
    std::fs::remove_file(&held).unwrap();
    w.until("all looks", |w| w.got.len() == had + asked as usize).await;
    let all = talks(&mut w, "").await;
    let wait: Vec<_> = all.iter().filter(|it| it.feed == "slack" && it.card.is_some()).map(|it| &*it.who).collect();
    assert_eq!(wait.len(), 2, "their cards are open: {all:?}");
}

#[tokio::test]
async fn what_was_written_to_me_in_slack_comes_once_with_names_and_the_rest_of_a_channel_does_not() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let slack = Slack::open().await;
    slack.says("D0000ADA", "", "U0000ADA", 60 * 24 * 4, "This was long before");
    slack.says("D0000ADA", "", "U0000ADA", 9, "Is the paper 300 g?");
    slack.says("C00DESIGN", "", "U000GRACE", 8, "Lunch, anybody?");
    slack.says("C00DESIGN", "", "U000GRACE", 7, &format!("Can <@{ME}> look at <https://a.example/x|the plan>?"));
    let mine = slack.says("C00DESIGN", "", ME, 6, "Which blue is it?");
    slack.says("C00DESIGN", &mine, "U0000ADA", 5, "The one for people &amp; questions");
    slack.says("D0000BOT", "", "U0000BOT", 4, "Build 12 is done");
    let answered = slack.says("C00DESIGN", "", "U0000ADA", 3, &format!("<@{ME}> four or five?"));
    slack.says("C00DESIGN", &answered, ME, 2, "Four");
    let id = slack.connected(&mut w, at).await;
    assert_eq!(w.servers[&id].mail, Some(true), "nobody has to switch it on");
    w.until("three wait", |w| came(w, "slack").len() == 3).await;
    let three = [
        ("Ada Byron", "The one for people & questions", "In #design"),
        ("Grace", "Can @Me look at the plan (https://a.example/x)?", "In #design"),
        ("Ada Byron", "Is the paper 300 g?", "To you alone"),
    ];
    assert_eq!(cards(&w), three, "I answered one, and a robot wants nothing");
    let brings: Vec<_> = w.servers[&id].brings.iter().map(|it| (&*it.what, it.went.clone())).collect();
    assert_eq!(brings, [("messages", Went::Well)]);

    // Its card can be there a moment before the talk knows of it.
    let mut all = talks(&mut w, "").await;
    for _ in 0..100 {
        if all.iter().any(|it| it.title == "Ada Byron" && it.card.is_some()) {
            break;
        }
        w.wait(100).await;
        all = talks(&mut w, "").await;
    }
    // The answered thread is now in Sent.
    let sent = page(&mut w, brain::Look { way: Some(brain::MailWay::Sent), count: 20, ..Default::default() }).await;
    assert_eq!(sent.len(), 1);
    assert!(sent[0].mine && sent[0].line.contains("Four"));
    let all: Vec<_> = all.iter().chain(&sent).filter(|it| it.feed == "slack").collect();
    assert_eq!(all.len(), 5, "what everybody says to everybody is not here: {all:?}");
    assert!(all.iter().all(|it| it.kind == brain::Kind::Message && !it.line.contains("Lunch")));
    let ada = all.iter().find(|it| it.title == "Ada Byron").unwrap();
    assert!(ada.many == 2 && ada.card.is_some(), "{ada:?}");

    // I answer her there, and it is over here. A second question of hers is a new one.
    slack.says("D0000ADA", "", ME, 1, "Yes");
    w.until("it is over", |w| came(w, "slack").len() == 2).await;
    slack.says("D0000ADA", "", "U0000ADA", 0, "And the envelope?");
    w.until("the next one", |w| cards(w).iter().any(|it| it.1 == "And the envelope?")).await;
    slack.looks(&mut w).await;
    assert_eq!(cards(&w).len(), 3, "each once: {:?}", cards(&w));
    let asked: std::collections::BTreeSet<_> = slack.there().calls.iter().map(|it| it.0.clone()).collect();
    assert_eq!(
        asked.into_iter().collect::<Vec<_>>(),
        ["auth.test", "oauth.v2.access", "search.messages", "users.info"]
    );
    assert_eq!(slack.times("users.info"), 4, "each name is asked for once");
    let (all, line) = slack.there().found;
    assert!(line * 2 < all, "{line} of {all} bytes went over the line");
    assert!(told(at).is_empty(), "no agent and no model had anything to do with it");
    assert!(holds(at, &slack.secret).is_empty(), "a sign-in was written to a file");
}

#[tokio::test]
async fn my_answer_goes_into_the_same_thread_once_after_my_allow_and_no_agent_can_write() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let slack = Slack::open().await;
    let asked = slack.says("C00DESIGN", "", "U000GRACE", 7, &format!("<@{ME}> which one?"));
    let id = slack.connected(&mut w, at).await;
    w.until("the question", |w| came(w, "slack").len() == 1).await;
    let card = came(&w, "slack")[0].clone();
    assert_eq!((card.replies, card.there.clone()), (true, Some((id, "#design".into()))));
    let thread = w.thread().await;
    let reads = "Servers: slack (slack_search, slack_for_me, slack_read, slack_channels)";
    assert_eq!(answer(&mut w, thread, "servers").await, reads);
    let place = format!("C00DESIGN:{asked}");
    let read = answer(&mut w, thread, &format!(r#"use slack slack_read {{"place": "{place}"}}"#)).await;
    assert!(read.contains("which one?") && read.contains("Grace") && !read.contains(&slack.secret), "{read}");
    let told = answer(&mut w, thread, "use slack slack_channels {}").await;
    assert!(told.contains("#design") && told.contains("Ada Byron"), "{told}");

    let says = |text: &str| Act::Control(DoControl::Reply { decision: card.id, text: text.into() });
    assert_eq!(w.no(says("Yes")).await, NoCode::Forbidden, "Nova only read there so far");
    w.ok(Act::Server(DoServer::May { id, may: May::Presses })).await;
    w.ok(says("The second <one> & only that")).await;
    let back = slack.visit(at, id, &format!("{READS},chat:write")).await;
    assert_eq!(slack.times("chat.postMessage"), 0, "nothing goes before the Allow");
    slack.allow(&back).await;
    w.until("it goes by itself", |w| {
        let it = w.decisions.iter().find(|it| it.id == card.id).unwrap();
        matches!(&it.state, Decided::Handled { how, .. } if how == "You answered it.")
    })
    .await;
    slack.looks(&mut w).await;
    let sent: Vec<_> =
        slack.there().calls.iter().filter(|it| it.0 == "chat.postMessage").map(|it| it.1.clone()).collect();
    assert_eq!(sent.len(), 1);
    assert_eq!((&*sent[0]["channel"], &sent[0]["thread_ts"]), ("C00DESIGN", &asked));
    assert_eq!(sent[0]["text"], "The second &lt;one&gt; &amp; only that");
    assert!(came(&w, "slack").is_empty(), "my own words are no news");
    let no = answer(&mut w, thread, &format!(r#"use slack slack_say {{"place": "{place}", "text": "From an agent"}}"#))
        .await;
    assert!(no.starts_with("No: "), "{no}");
    assert_eq!(slack.times("chat.postMessage"), 1);
}

#[tokio::test]
async fn slack_runs_on_with_a_new_key_says_when_it_was_asked_too_often_and_asks_me_once_i_took_nova_out() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let slack = Slack::open().await;
    slack.says("D0000ADA", "", "U0000ADA", 9, "Is the paper 300 g?");
    let id = slack.connected(&mut w, at).await;
    w.until("the question", |w| came(w, "slack").len() == 1).await;
    slack.there().over = true;
    slack.says("D0000ADA", "", "U0000ADA", 1, "Or 200 g?");
    w.until("with the next key", |w| cards(w).iter().any(|it| it.1 == "Or 200 g?")).await;
    assert_eq!(
        (slack.there().grants, w.servers[&id].login),
        (2, Some(Login::Saved)),
        "one new key, and nobody was asked"
    );

    slack.there().busy = Some(("conversations.history".into(), 1));
    let thread = w.thread().await;
    let ask = r#"use slack slack_read {"place": "D0000ADA"}"#;
    assert_eq!(answer(&mut w, thread, ask).await, "No: Slack was asked too often. Try again in a minute.");
    assert!(answer(&mut w, thread, ask).await.contains("300 g"));
    assert_eq!(w.servers[&id].works, Works::Yes);

    slack.there().out = true;
    fails(&mut w, id, "Sign in again").await;
    assert_eq!(w.servers[&id].login, Some(Login::Expired), "its row has the button");
    assert_eq!(cards(&w).len(), 1, "what stood there stands");
}

/// As the app of Nova is set up at Slack.
#[tokio::test]
async fn a_key_that_never_runs_out_is_no_fault_and_once_i_took_nova_out_i_sign_in_again() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let slack = Slack::open().await;
    slack.there().stays = true;
    slack.says("D0000ADA", "", "U0000ADA", 9, "Is the paper 300 g?");
    let id = slack.connected(&mut w, at).await;
    w.until("the question", |w| came(w, "slack").len() == 1).await;
    slack.looks(&mut w).await;
    assert_eq!((slack.there().grants, w.servers[&id].login), (1, Some(Login::Saved)));

    slack.there().out = true;
    fails(&mut w, id, "Sign in again").await;
    assert_eq!((slack.there().grants, w.servers[&id].login), (1, Some(Login::Expired)));
    // Tried once more without a new sign-in, it is still one that ran out and not one that never was.
    let was = w.servers[&id].rev;
    w.ok(Act::Server(DoServer::Try { id })).await;
    w.until("it was tried", |w| w.servers[&id].rev > was && matches!(w.servers[&id].works, Works::No(_))).await;
    fails(&mut w, id, "Sign in again").await;
    let back = slack.visit(at, id, READS).await;
    slack.allow(&back).await;
    works(&mut w, id).await;
    slack.says("D0000ADA", "", "U0000ADA", 1, "Or 200 g?");
    w.until("it goes on", |w| cards(w).iter().any(|it| it.1 == "Or 200 g?")).await;
}

/// One switch, for its tools and for what of it lies in the Inbox.
#[tokio::test]
async fn agents_read_slack_from_the_start_and_nothing_of_it_once_i_say_no() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let slack = Slack::open().await;
    slack.says("D0000ADA", "", "U0000ADA", 9, "Is the paper 300 g?");
    let id = slack.connected(&mut w, at).await;
    w.until("the question", |w| came(w, "slack").len() == 1).await;
    // The card comes first, and then what it was made of lies in the Inbox.
    while !talks(&mut w, "").await.iter().any(|it| it.feed == "slack") {}
    let thread = w.thread().await;
    let finds = r#"tool find {"words": "paper"}"#;
    for on in [true, false, true] {
        if w.servers[&id].agents != on {
            w.ok(Act::Server(DoServer::Agents { id, on })).await;
        }
        assert_eq!(answer(&mut w, thread, "servers").await.contains("slack_read"), on);
        let read = answer(&mut w, thread, r#"use slack slack_read {"place": "D0000ADA"}"#).await;
        assert_eq!(read.contains("300 g"), on, "{read}");
        let found = answer(&mut w, thread, finds).await;
        assert_eq!(found.contains("300 g"), on, "{found}");
    }
    assert_eq!(came(&w, "slack").len(), 1, "mine it stays all the time");
}

/// Nova made it with the person, and it is theirs alone. Its number is no secret, and is kept for the next sign-in.
#[tokio::test]
async fn i_sign_in_through_an_app_of_my_own_and_again_after_a_restart() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let mut host = Engine::start(at);
    let mut w = Window::open(at);
    let slack = Slack::open().await;
    slack.there().app = "4711001122.9922003344".into();
    slack.says("D0000ADA", "", "U0000ADA", 9, "Is the paper 300 g?");
    let id = slack.connected(&mut w, at).await;
    w.until("the question", |w| came(w, "slack").len() == 1).await;
    slack.there().over = true;
    slack.says("D0000ADA", "", "U0000ADA", 1, "Or 200 g?");
    w.until("with the next key", |w| cards(w).iter().any(|it| it.1 == "Or 200 g?")).await;

    host.kill();
    host.start_again();
    let mut w = Window::open(at);
    slack.there().out = true;
    fails(&mut w, id, "Sign in again").await;
    let back = slack.visit(at, id, READS).await;
    slack.allow(&back).await;
    works(&mut w, id).await;

    // Another one of theirs takes its place, and the sign-in through the first one counts no more.
    slack.there().app = "4711001122.5500660077".into();
    assert_eq!(slack.connected_anew(&mut w, at).await, id);
}

#[tokio::test]
async fn mail_ways_slack_keeps_standalone_channel_posts_without_a_card() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let slack = Slack::open().await;
    slack.says("C00DESIGN", "", ME, 1, "Standalone question?");
    slack.says("D0000ADA", "", "U0000ADA", 2, "Ready?");
    slack.connected(&mut w, at).await;
    w.until("one waits", |w| came(w, "slack").len() == 1).await;
    slack.looks(&mut w).await;
    let got = talks(&mut w, "Standalone").await;
    assert_eq!(got.len(), 1);
    assert_eq!(cards(&w).len(), 1);
}

#[tokio::test]
async fn mail_review_truncated_sent_posts_do_not_keep_deleted_cards() {
    let folder = tempfile::tempdir().unwrap();
    let at = folder.path();
    let _host = Engine::start(at);
    let mut w = Window::open(at);
    let slack = Slack::open().await;
    for n in 1..=101 {
        slack.says("C00DESIGN", "", ME, n, "Standalone");
    }
    slack.says("D0000ADA", "", "U0000ADA", 1, "Ready?");
    slack.connected(&mut w, at).await;
    w.until("one waits", |w| cards(w).len() == 1).await;
    slack.there().said.retain(|it| it.2 == ME);
    slack.looks(&mut w).await;
    assert!(cards(&w).is_empty());
}
