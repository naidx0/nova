//! Gmail into memory: the person picks mail by a label, a search or the last N days, sees how many mails match before
//! anything is read ([`Api::gmail_import_count`]), and says yes ([`Api::gmail_import_run`]): each mail becomes a note in
//! their own memory that says where it came from, and the Memory page's Requests lists the import with its source.
//!
//! The mail comes from a connector of the person's (Settings > Tools) whose server has Gmail's tools
//! (`search_threads`, `get_thread`), called by Nova itself, never by an agent. A stdio server runs through
//! `seqd connector-run` in a run of the import's own ([`as_import_run`]): that run's grant is those two tools and
//! `list_labels`, read only, whatever the connector's grant lets agents do, so nothing else can be called in it. An
//! HTTP server is called through the app's bridge, and only with those tools. Tests use the fake server
//! `tests/fixtures/fake-mcp/gmail.mjs`, never a mailbox.
use crate::{Api, R};
use sequence_core::connectors::{self as cx, Connector, StdioSession};
use sequence_core::memlayers::{Layer, MemOpts, Origin, Place, Who, MAX_TEXT};
use sequence_core::Store;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::time::Duration;

/// A note's source, as the Memory page shows who wrote it.
pub const SOURCE: &str = "Gmail import";
/// Where the notes came from, in the Requests table and on a note's origin.
pub const LABEL: &str = "Gmail";
/// The most mails one import reads. A pick that matches more says so at its count and imports the newest this many.
pub const CAP: usize = 200;
/// The tools a server must have for the import to use it.
pub const NEEDS: [&str; 2] = ["search_threads", "get_thread"];
/// Every tool the import calls: [`NEEDS`] and the labels for the picker.
pub const CALLS: [&str; 3] = ["search_threads", "get_thread", "list_labels"];
/// How long a count stands as the person's yes to import it.
pub const CONSENT_MS: i64 = 30 * 60 * 1000;
/// The kv row that holds the last count: the query and when.
const COUNTED: &str = "gmail_import.counted";
const PAGE: usize = 50;
const WAIT: Duration = Duration::from_secs(30);

/// What the person picked: one label, a search in Gmail's words, the last `days` days, or several of them together.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Pick {
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub search: Option<String>,
    #[serde(default)]
    pub days: Option<u32>,
}

impl Pick {
    /// The pick in Gmail's search words (`label:clients newer_than:7d words`); refused when it picks nothing.
    pub fn query(&self) -> Result<String, String> {
        let mut words = Vec::new();
        if let Some(l) = self
            .label
            .as_deref()
            .map(str::trim)
            .filter(|l| !l.is_empty())
        {
            words.push(format!("label:{}", l.replace(' ', "-")));
        }
        if let Some(d) = self.days.filter(|d| *d > 0) {
            words.push(format!("newer_than:{d}d"));
        }
        if let Some(s) = self
            .search
            .as_deref()
            .map(str::trim)
            .filter(|s| !s.is_empty())
        {
            words.push(s.to_string());
        }
        match words.is_empty() {
            true => Err("Pick a label, a search or a number of days.".into()),
            false => Ok(words.join(" ")),
        }
    }
}

/// A count: how many mails the pick matches (at most [`CAP`] + 1 are counted), and whether there are more than the
/// import reads.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Counted {
    pub query: String,
    pub count: usize,
    pub capped: bool,
}

/// What an import did: the notes it added, the mails already in memory with the same words, and the mails it could
/// not read.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Imported {
    pub query: String,
    pub added: usize,
    pub kept: usize,
    pub failed: usize,
}

/// The connector the import reads through.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Source {
    pub id: String,
    pub name: String,
}

/// One mail as a note is made of it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Mail {
    pub id: String,
    pub from: String,
    pub subject: String,
    pub date: String,
    pub body: String,
    pub url: String,
}

/// The first string among `keys` in `v`.
fn field(v: &Value, keys: &[&str]) -> String {
    keys.iter()
        .find_map(|k| v[*k].as_str())
        .unwrap_or_default()
        .trim()
        .to_string()
}

/// The mails of one `get_thread` answer (`thread` is the thread's id, for a message that has none).
pub fn mails_of(answer: &Value, thread: &str) -> Vec<Mail> {
    let msgs = answer["messages"]
        .as_array()
        .cloned()
        .unwrap_or_else(|| vec![answer.clone()]);
    msgs.iter()
        .map(|m| Mail {
            id: Some(field(m, &["id", "messageId"]))
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| thread.to_string()),
            from: field(m, &["sender", "from"]),
            subject: field(m, &["subject"]),
            date: field(m, &["date", "internalDate"]),
            body: field(m, &["plainTextBody", "body", "snippet"]),
            url: field(m, &["viewUrl", "url", "webLink"]),
        })
        .filter(|m| !m.subject.is_empty() || !m.body.is_empty())
        .collect()
}

/// Who sent a mail, by name: `Rosa Vint <rosa@...>` is Rosa Vint (a note's text keeps no address; memory redacts it).
fn sender(from: &str) -> &str {
    match from.split_once('<') {
        Some((name, _)) if !name.trim().is_empty() => name.trim().trim_matches('"'),
        _ => from.trim(),
    }
}

/// A mail's note: its subject, who sent it and when, then its words, cut to what a note holds.
pub fn note_text(m: &Mail) -> String {
    let subject = if m.subject.is_empty() {
        "(no subject)"
    } else {
        &m.subject
    };
    let mut head = subject.to_string();
    match (
        m.from.is_empty(),
        m.date.get(..10).filter(|_| !m.date.is_empty()),
    ) {
        (false, Some(d)) => head += &format!(". From {} on {d}", sender(&m.from)),
        (false, None) => head += &format!(". From {}", sender(&m.from)),
        (true, Some(d)) => head += &format!(". On {d}"),
        (true, None) => {}
    }
    let text = format!("{head}: {}", m.body)
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");
    match text.chars().count() > MAX_TEXT {
        true => {
            text.chars()
                .take(MAX_TEXT - 1)
                .collect::<String>()
                .trim_end()
                .to_string()
                + "\u{2026}"
        }
        false => text,
    }
}

/// A server's tools, called in turn.
pub(crate) trait Tools {
    async fn call(&mut self, tool: &'static str, args: Value) -> Result<Value, String>;
}

/// The thread ids the query matches, newest first as the server gives them, at most `max`.
async fn ids(t: &mut impl Tools, query: &str, max: usize) -> Result<Vec<String>, String> {
    let mut out: Vec<String> = Vec::new();
    let mut token: Option<String> = None;
    while out.len() < max {
        let mut args = json!({"query": query, "pageSize": PAGE, "view": "THREAD_VIEW_IDS_ONLY"});
        if let Some(t) = &token {
            args["pageToken"] = json!(t);
        }
        let page = t.call("search_threads", args).await?;
        let got: Vec<String> = page["threads"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|t| t["id"].as_str().map(String::from))
            .collect();
        if got.is_empty() {
            break;
        }
        out.extend(got);
        token = page["nextPageToken"]
            .as_str()
            .filter(|s| !s.is_empty())
            .map(String::from);
        if token.is_none() {
            break;
        }
    }
    out.truncate(max);
    Ok(out)
}

/// How many mails `query` matches, reading no mail: ids only, at most [`CAP`] + 1.
pub(crate) async fn count(t: &mut impl Tools, query: &str) -> Result<Counted, String> {
    let n = ids(t, query, CAP + 1).await?.len();
    Ok(Counted {
        query: query.into(),
        count: n.min(CAP),
        capped: n > CAP,
    })
}

/// The mails `query` matches, the newest [`CAP`]: each thread read in turn. A thread that cannot be read is counted,
/// not fatal.
pub(crate) async fn read(t: &mut impl Tools, query: &str) -> Result<(Vec<Mail>, usize), String> {
    let mut mails = Vec::new();
    let mut failed = 0;
    for id in ids(t, query, CAP).await? {
        match t
            .call(
                "get_thread",
                json!({"threadId": id, "messageFormat": "PLAIN_TEXT"}),
            )
            .await
        {
            Ok(a) => mails.extend(mails_of(&a, &id)),
            Err(_) => failed += 1,
        }
    }
    Ok((mails, failed))
}

/// The person's yes: the count of `query` just shown to them.
pub fn remember_count(store: &Store, query: &str, at: i64) -> Result<(), String> {
    store
        .set_kv(COUNTED, &json!({"query": query, "at": at}).to_string())
        .map_err(|e| e.to_string())
}

/// Whether `query` was counted within [`CONSENT_MS`] of `now`: the import reads only what the person saw counted.
pub fn consented(store: &Store, query: &str, now: i64) -> bool {
    let Some(v) = store
        .kv(COUNTED)
        .ok()
        .flatten()
        .and_then(|s| serde_json::from_str::<Value>(&s).ok())
    else {
        return false;
    };
    v["query"].as_str() == Some(query)
        && v["at"]
            .as_i64()
            .is_some_and(|at| now - at <= CONSENT_MS && at <= now)
}

/// Write `mails` as notes in the person's own memory, each saying it came from Gmail, then one row in the request log
/// listing them. A mail whose words are already a note adds nothing (`kept`).
pub fn write(
    store: &Store,
    query: &str,
    mails: &[Mail],
    failed: usize,
) -> Result<Imported, String> {
    let me = Who::Person("me".into());
    let mut done = Imported {
        query: query.into(),
        failed,
        ..Default::default()
    };
    let mut uids = Vec::new();
    for m in mails {
        let opts = MemOpts {
            kind: "note".into(),
            source: SOURCE.into(),
            // No topic: a note on the same topic replaces the older one, so a shared one would leave one mail standing.
            origin: Origin {
                anchor: None,
                kind: "import".into(),
                reference: if m.url.is_empty() {
                    m.id.clone()
                } else {
                    m.url.clone()
                },
                label: LABEL.into(),
            },
            // Someone else wrote it: unverified until the person accepts it, as a run's note is.
            unreviewed: true,
            ..Default::default()
        };
        let before = store.mem_last_id();
        let e = store.mem_remember(&me, &Place::default(), Layer::Person, &note_text(m), &opts)?;
        match e.id <= before {
            true => done.kept += 1,
            false => done.added += 1,
        }
        uids.push(e.uid);
    }
    store.mem_log_import(LABEL, query, &uids)?;
    Ok(done)
}

/// The connectors whose server has Gmail's tools ([`NEEDS`]), as its last count listed them.
pub fn sources(all: &[Connector]) -> Vec<Source> {
    all.iter()
        .filter(|c| NEEDS.iter().all(|t| c.tools.iter().any(|x| x == t)))
        .map(|c| Source {
            id: c.id.clone(),
            name: c.name.clone(),
        })
        .collect()
}

/// The runs an import opened, while they are open.
static RUNS: std::sync::LazyLock<sequence_core::sync::Mutex<std::collections::HashSet<String>>> =
    std::sync::LazyLock::new(Default::default);

/// `c` as the app judges a call in `run`: in an import's own run its grant is [`CALLS`], read only, and nothing else
/// (a send, a write or any other tool is refused); in any other run, `c` as stored.
pub fn as_import_run(run: &str, mut c: Connector) -> Connector {
    if RUNS.lock().unwrap().contains(run) {
        c.grants = [cx::Scope::Read].into();
        c.read_hints.clear();
        c.tool_scopes = CALLS
            .iter()
            .map(|t| (t.to_string(), cx::Scope::Read))
            .collect();
    }
    c
}

/// An open line to a connector's server.
enum Line {
    Stdio {
        s: StdioSession,
        run: String,
        live: std::sync::Arc<crate::live::Live>,
    },
    Http {
        b: seq_http_bridge::Bridge,
        next: u64,
    },
}

impl Tools for Line {
    async fn call(&mut self, tool: &'static str, args: Value) -> Result<Value, String> {
        match self {
            Line::Stdio { s, .. } => s.call(tool, args, WAIT).await,
            Line::Http { b, next } => {
                *next += 1;
                let id = *next;
                let got = b.send(&json!({"jsonrpc":"2.0","id":id,"method":"tools/call","params":{"name":tool,"arguments":args}})).await?;
                let r = got
                    .into_iter()
                    .find(|m| m["id"] == json!(id))
                    .ok_or("The server did not answer.")?;
                if let Some(e) = r.get("error") {
                    return Err(format!(
                        "The server refused: {}",
                        e["message"].as_str().unwrap_or("error")
                    ));
                }
                cx::tool_payload(&r["result"])
            }
        }
    }
}

impl Line {
    /// Open `c`'s server for Nova's own calls. A stdio server runs through the connector wrapper in a run of its own,
    /// registered as a tool count's is, whose read calls the person's yes already covers.
    async fn open(app: &Api, c: &Connector) -> Result<Line, String> {
        if c.kind == cx::Kind::Http {
            let h = crate::connectors::header_secrets(&*seq_vault::default_store(), c)?;
            let b = seq_http_bridge::Bridge::new(&c.url, &h, WAIT)?;
            let hello = json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18","capabilities":{},"clientInfo":{"name":"sequence","version":"1"}}});
            b.send(&hello).await?;
            b.send(&json!({"jsonrpc":"2.0","method":"notifications/initialized"}))
                .await?;
            return Ok(Line::Http { b, next: 1 });
        }
        let live = app.live.get().ok_or("The app is still starting.")?.clone();
        let mut l = cx::launch(
            c,
            &live.seqd.to_string_lossy(),
            &live.socket.to_string_lossy(),
            Some("gmail-import"),
        );
        let (run, token) = live.register_connector_probe(&l);
        if let Some(i) = l.args.iter().position(|a| a == "--run") {
            l.args[i + 1] = run.clone();
        }
        live.register_connector_probe_args(&run, &l.args[1..]);
        // The person's yes to the count is the yes to this run's reads; its grant holds it to them.
        RUNS.lock().unwrap().insert(run.clone());
        live.hub
            .set_run_mode(&run, sequence_core::approval::Mode::Skip);
        let env = [("SEQ_RUN_TOKEN".to_string(), token)];
        match StdioSession::start(&l.command, &l.args, &env, WAIT).await {
            Ok(s) => Ok(Line::Stdio { s, run, live }),
            Err(e) => {
                RUNS.lock().unwrap().remove(&run);
                live.release_connector_probe(&run);
                Err(e)
            }
        }
    }

    async fn close(self) {
        if let Line::Stdio { s, run, live } = self {
            s.close().await;
            RUNS.lock().unwrap().remove(&run);
            live.release_connector_probe(&run);
        }
    }
}

impl Api {
    /// The connector the import reads through, the first that has Gmail's tools; none when no server has them. Read
    /// on the UI's own connection ([`Api::ui_store`]): the Import page draws it, and an agent holding the store must
    /// not stall the page.
    pub fn gmail_import_source(&self) -> R<Option<Source>> {
        let all = self
            .ui_store()
            .lock()
            .unwrap()
            .connectors()
            .map_err(|e| e.to_string())?;
        Ok(sources(&all).into_iter().next())
    }

    fn gmail_connector(&self) -> R<Connector> {
        let all = self
            .store
            .lock()
            .unwrap()
            .connectors()
            .map_err(|e| e.to_string())?;
        let s = sources(&all)
            .into_iter()
            .next()
            .ok_or("Connect a Gmail server on Tools first.")?;
        Ok(all.into_iter().find(|c| c.id == s.id).expect("listed"))
    }

    /// The mailbox's labels, for the picker. Reads no mail.
    pub async fn gmail_import_labels(&self) -> R<Vec<String>> {
        let c = self.gmail_connector()?;
        let mut line = Line::open(self, &c).await?;
        let got = line.call("list_labels", json!({})).await;
        line.close().await;
        let mut names: Vec<String> = got?["labels"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|l| l["name"].as_str().map(String::from))
            .collect();
        sequence_core::sort::by_key(&mut names, |n| n.to_lowercase());
        Ok(names)
    }

    /// How many mails `pick` matches, reading none. Shown to the person, it is what their yes covers.
    pub async fn gmail_import_count(&self, pick: Pick) -> R<Counted> {
        let query = pick.query()?;
        let c = self.gmail_connector()?;
        let mut line = Line::open(self, &c).await?;
        let got = count(&mut line, &query).await;
        line.close().await;
        let got = got?;
        remember_count(
            &self.store.lock().unwrap(),
            &query,
            crate::routines::now_ms(),
        )?;
        Ok(got)
    }

    /// Import what `pick` matches into the person's own memory. Refused unless that pick was counted for the person in
    /// the last half hour ([`consented`]); the yes is used once.
    pub async fn gmail_import_run(&self, pick: Pick) -> R<Imported> {
        let query = pick.query()?;
        {
            let s = self.store.lock().unwrap();
            if !consented(&s, &query, crate::routines::now_ms()) {
                return Err("Count the mails first, then import them.".into());
            }
            let _ = s.delete_kv(COUNTED);
        }
        let c = self.gmail_connector()?;
        let mut line = Line::open(self, &c).await?;
        let got = read(&mut line, &query).await;
        line.close().await;
        let (mails, failed) = got?;
        let done = write(&self.store.lock().unwrap(), &query, &mails, failed)?;
        crate::connectors::changed(self);
        Ok(done)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A mailbox in memory that answers the two tools as the fake server does, and keeps every call.
    struct Mailbox {
        threads: Vec<(String, Value)>,
        calls: Vec<(String, Value)>,
        fail: Vec<String>,
    }

    impl Tools for Mailbox {
        async fn call(&mut self, tool: &'static str, args: Value) -> Result<Value, String> {
            self.calls.push((tool.into(), args.clone()));
            match tool {
                "search_threads" => {
                    let from: usize = args["pageToken"].as_str().map_or(0, |t| t.parse().unwrap());
                    let size = args["pageSize"].as_u64().unwrap() as usize;
                    let page: Vec<Value> = self
                        .threads
                        .iter()
                        .skip(from)
                        .take(size)
                        .map(|(id, _)| json!({"id": id}))
                        .collect();
                    let mut out = json!({"threads": page});
                    if from + size < self.threads.len() {
                        out["nextPageToken"] = json!((from + size).to_string());
                    }
                    Ok(out)
                }
                "get_thread" => {
                    let id = args["threadId"].as_str().unwrap();
                    if self.fail.iter().any(|f| f == id) {
                        return Err("No such thread".into());
                    }
                    Ok(self
                        .threads
                        .iter()
                        .find(|(t, _)| t == id)
                        .unwrap()
                        .1
                        .clone())
                }
                other => panic!("the import never calls {other}"),
            }
        }
    }

    fn thread(id: &str, subject: &str, body: &str) -> (String, Value) {
        let msg = json!({"id": format!("{id}-m1"), "sender": "Rosa Vint <rosa@harbor-labs.example>", "subject": subject,
            "date": "2026-11-30T09:00:00Z", "plainTextBody": body, "viewUrl": format!("https://mail.example/#all/{id}")});
        (id.to_string(), json!({"id": id, "messages": [msg]}))
    }

    fn mailbox(n: usize) -> Mailbox {
        Mailbox {
            threads: (0..n)
                .map(|i| {
                    thread(
                        &format!("t-{i}"),
                        &format!("Mail {i}"),
                        &format!("Words of mail {i}."),
                    )
                })
                .collect(),
            calls: vec![],
            fail: vec![],
        }
    }

    fn block<T>(f: impl std::future::Future<Output = T>) -> T {
        tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap()
            .block_on(f)
    }

    #[test]
    fn a_pick_is_gmails_search_words_and_an_empty_one_is_refused() {
        let p = |label: Option<&str>, search: Option<&str>, days: Option<u32>| Pick {
            label: label.map(Into::into),
            search: search.map(Into::into),
            days,
        };
        assert_eq!(
            p(Some("Clients"), None, None).query().unwrap(),
            "label:Clients"
        );
        assert_eq!(
            p(Some("Big clients"), Some("invoice"), Some(7))
                .query()
                .unwrap(),
            "label:Big-clients newer_than:7d invoice"
        );
        assert_eq!(p(None, None, Some(30)).query().unwrap(), "newer_than:30d");
        assert!(
            p(Some("  "), Some(""), Some(0)).query().is_err(),
            "nothing picked"
        );
    }

    /// The count reads ids only, pages through them, and stops one past the cap.
    #[test]
    fn a_count_reads_no_mail_and_stops_past_the_cap() {
        let mut b = mailbox(7);
        assert_eq!(
            block(count(&mut b, "label:Clients")).unwrap(),
            Counted {
                query: "label:Clients".into(),
                count: 7,
                capped: false
            }
        );
        assert!(
            b.calls
                .iter()
                .all(|(t, a)| t == "search_threads" && a["view"] == "THREAD_VIEW_IDS_ONLY"),
            "{:?}",
            b.calls
        );
        let mut big = mailbox(CAP + 60);
        let c = block(count(&mut big, "q")).unwrap();
        assert_eq!((c.count, c.capped), (CAP, true));
        assert_eq!(
            big.calls.len(),
            (CAP + 1).div_ceil(PAGE),
            "no page past the cap"
        );
    }

    /// Each mail is its own note in the person's memory, from Gmail and opening the mail; two mails with one subject
    /// are two notes; a mail already kept adds nothing; the import is one row in Requests that lists the notes.
    #[test]
    fn every_mail_is_a_note_that_says_it_came_from_gmail() {
        let s = Store::memory_db().unwrap();
        let mut b = mailbox(0);
        b.threads = vec![
            thread("t-1", "Staging access", "Staging is at staging.example."),
            thread("t-2", "Staging access", "The password rotates monthly."),
        ];
        let (mails, failed) = block(read(&mut b, "label:Clients")).unwrap();
        let done = write(&s, "label:Clients", &mails, failed).unwrap();
        assert_eq!(
            (done.added, done.kept, done.failed),
            (2, 0, 0),
            "one subject, two mails, two notes"
        );
        let notes = s.mem_owned(&Who::Person("me".into())).unwrap();
        assert_eq!(notes.len(), 2);
        let n = notes.iter().find(|n| n.text.contains("rotates")).unwrap();
        assert_eq!(
            (
                n.source.as_str(),
                n.origin.kind.as_str(),
                n.origin.label.as_str()
            ),
            (SOURCE, "import", LABEL)
        );
        assert_eq!(n.origin.reference, "https://mail.example/#all/t-2");
        assert!(
            notes.iter().all(|n| !n.reviewed),
            "a mail is someone else's words: unverified until accepted"
        );
        assert_eq!(
            n.text,
            "Staging access. From Rosa Vint on 2026-11-30: The password rotates monthly."
        );
        let again = write(&s, "label:Clients", &mails, 0).unwrap();
        assert_eq!(
            (again.added, again.kept),
            (0, 2),
            "the same mail twice adds nothing"
        );
        let rows = s.mem_requests(5).unwrap();
        assert_eq!(
            (
                rows[0].via.as_str(),
                rows[0].place.as_deref(),
                rows[0].hits,
                rows[0].query.as_str()
            ),
            ("import", Some(LABEL), 2, "label:Clients")
        );
        assert_eq!(rows[0].notes.len(), 2);
    }

    /// A thread the server cannot give is counted as failed; the rest import.
    #[test]
    fn a_thread_that_fails_is_counted_and_the_rest_import() {
        let s = Store::memory_db().unwrap();
        let mut b = mailbox(3);
        b.fail = vec!["t-1".into()];
        let (mails, failed) = block(read(&mut b, "q")).unwrap();
        let done = write(&s, "q", &mails, failed).unwrap();
        assert_eq!((done.added, done.failed), (2, 1));
    }

    /// A long mail is cut to what a note holds, and the note keeps.
    #[test]
    fn a_long_mail_is_cut_to_a_notes_length() {
        let m = Mail {
            subject: "Long".into(),
            body: "word ".repeat(1000),
            ..Default::default()
        };
        let t = note_text(&m);
        assert_eq!(t.chars().count(), MAX_TEXT);
        assert!(sequence_core::memlayers::clean(&t).is_ok());
    }

    /// The import reads only what the person saw counted, within the half hour; another pick is not covered.
    #[test]
    fn an_import_needs_the_count_of_the_same_pick_first() {
        let s = Store::memory_db().unwrap();
        assert!(!consented(&s, "label:Clients", 1_000), "never counted");
        remember_count(&s, "label:Clients", 1_000).unwrap();
        assert!(consented(&s, "label:Clients", 1_000 + CONSENT_MS));
        assert!(!consented(&s, "label:Receipts", 1_000), "another pick");
        assert!(
            !consented(&s, "label:Clients", 1_001 + CONSENT_MS),
            "a count too old"
        );
    }

    fn row(id: &str, tools: &[&str], grants: &[&str]) -> Connector {
        serde_json::from_value(json!({"id": id, "name": id, "server": format!("seqc_{id}"), "kind": "stdio", "created_at": 0,
            "tools": tools, "grants": grants}))
        .unwrap()
    }

    /// A connector whose server has both of Gmail's tools is a source; one without them is not.
    #[test]
    fn a_source_is_a_server_with_gmails_tools() {
        let all = [
            row("docs", &["search", "fetch"], &["read"]),
            row("half", &["search_threads"], &["read"]),
            row(
                "mail",
                &["search_threads", "get_thread", "send_message"],
                &["read"],
            ),
        ];
        let got: Vec<String> = sources(&all).into_iter().map(|s| s.id).collect();
        assert_eq!(got, ["mail"]);
    }

    /// In an import's own run the connector's grant is the three read tools and nothing else, even on a server whose
    /// stored grant lets agents write; any other run sees the stored row. A server added by hand has no read tools of
    /// its own (its hints count for nothing), so without this its reads would be refused.
    #[test]
    fn an_import_run_may_call_its_three_read_tools_and_nothing_else() {
        let mail = row(
            "mail",
            &[
                "search_threads",
                "get_thread",
                "list_labels",
                "send_message",
                "trash_thread",
            ],
            &["read", "write"],
        );
        let other = as_import_run("someone-elses-run", mail.clone());
        assert_eq!(other, mail, "another run: the row as stored");
        let read_only = row("mail", &["search_threads"], &["read"]);
        assert!(
            !cx::allowed(&read_only, "search_threads", None),
            "control: a hand-added server's search is not a read"
        );
        RUNS.lock().unwrap().insert("import-run-1".into());
        let own = as_import_run("import-run-1", mail.clone());
        RUNS.lock().unwrap().remove("import-run-1");
        for t in CALLS {
            assert!(cx::allowed(&own, t, cx::hint(&own, t)), "{t}");
        }
        for t in ["send_message", "trash_thread", "anything_else"] {
            assert!(
                !cx::allowed(&own, t, cx::hint(&own, t)),
                "{t} is out of the import's grant"
            );
        }
        assert_eq!(
            as_import_run("import-run-1", mail.clone()),
            mail,
            "a closed run is an ordinary one"
        );
    }
}
